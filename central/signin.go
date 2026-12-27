package main

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/url"
	"regexp"
	"time"

	"github.com/go-webauthn/webauthn/protocol"
	"github.com/go-webauthn/webauthn/webauthn"
	"golang.org/x/oauth2"
	"golang.org/x/oauth2/github"
	"golang.org/x/oauth2/google"
)

// ---- a sign-in under way ----

var errLate = no{http.StatusBadRequest, "late"}

func (s *Server) hold(kind string, data any) (string, error) {
	token := random(32)
	b, err := json.Marshal(data)
	if err != nil {
		return "", err
	}
	if _, err := s.run("DELETE FROM waiting WHERE until < ?", s.ms()); err != nil {
		return "", err
	}
	_, err = s.run("INSERT INTO waiting (hash, kind, data, until) VALUES (?, ?, ?, ?)", hash(token), kind, b, s.now().Add(wait).UnixMilli())
	return token, err
}

const held = " FROM waiting WHERE hash = ? AND kind = ? AND until > ?"

func look[T any](s *Server, kind, token string) (T, error) {
	return found[T](s, "SELECT data"+held, kind, token)
}

// take works once, also when what comes after it fails.
func take[T any](s *Server, kind, token string) (T, error) {
	return found[T](s, "DELETE"+held+" RETURNING data", kind, token)
}

func found[T any](s *Server, query, kind, token string) (T, error) {
	var is T
	var b []byte
	err := s.db.QueryRow(query, hash(token), kind, s.ms()).Scan(&b)
	if errors.Is(err, sql.ErrNoRows) {
		return is, errLate
	}
	if err != nil {
		return is, err
	}
	return is, json.Unmarshal(b, &is)
}

// ---- GitHub and Google ----

// Keys are what each gives to a site that is registered there.
type Keys struct{ ID, Secret string }

type way struct {
	name string
	me   string
	oauth2.Config
}

// person is who somebody is there. Only their number is kept to know them by: a login or an e-mail changes hands.
type person struct{ Way, Subject, Label, Name, Photo string }

func offered(c Config) []*way {
	var list []*way
	add := func(name, me string, keys Keys, at oauth2.Endpoint, scopes ...string) {
		if keys.ID != "" && keys.Secret != "" {
			list = append(list, &way{name, me, oauth2.Config{ClientID: keys.ID, ClientSecret: keys.Secret, Endpoint: at, Scopes: scopes, RedirectURL: c.Address + "/back/" + name}})
		}
	}
	add("github", "https://api.github.com/user", c.GitHub, github.Endpoint)
	add("google", "https://openidconnect.googleapis.com/v1/userinfo", c.Google, google.Endpoint, "openid", "profile")
	return list
}

func (s *Server) way(r *http.Request) (*way, error) {
	for _, w := range s.offered {
		if w.name == r.PathValue("way") {
			return w, nil
		}
	}
	return nil, no{http.StatusNotFound, "gone"}
}

// asked is what waits while the person is at GitHub or Google. Account is there when who is in adds one more way to their own.
type asked struct {
	Way, Verifier, Account string
	// Front: it began at the server of the pages, which has the cookie of it.
	Front bool
}

func (s *Server) goTo(w http.ResponseWriter, r *http.Request) error {
	way, err := s.way(r)
	if err != nil {
		return err
	}
	mine, err := s.session(r)
	if err != nil && !errors.Is(err, errOut) {
		return err
	}
	is := asked{way.name, oauth2.GenerateVerifier(), mine.account, s.fronted(r)}
	// One token for both: the state proves that the way back is of this ask, and the cookie that it is of this browser.
	state, err := s.hold("go", is)
	if err != nil {
		return err
	}
	setCookie(w, "go", state, int(wait.Seconds()))
	http.Redirect(w, r, way.AuthCodeURL(state, oauth2.S256ChallengeOption(is.Verifier), oauth2.SetAuthURLParam("prompt", "select_account")), http.StatusFound)
	return nil
}

// back always ends at the page, which says what happened: the person is looking at a browser, not at an API.
func (s *Server) back(w http.ResponseWriter, r *http.Request) error {
	// GitHub knows one address, which is this one.
	if is, err := look[asked](s, "go", r.URL.Query().Get("state")); err == nil && is.Front && !s.fronted(r) {
		http.Redirect(w, r, s.front+r.URL.RequestURI(), http.StatusFound)
		return nil
	}
	word, err := s.cameBack(w, r)
	var is no
	if errors.As(err, &is) {
		word = is.word
	} else if err != nil {
		return err
	}
	to := "/account"
	if word != "" {
		to += "?said=" + word
	}
	setCookie(w, "go", "", 0)
	http.Redirect(w, r, to, http.StatusFound)
	return nil
}

func (s *Server) cameBack(w http.ResponseWriter, r *http.Request) (string, error) {
	way, err := s.way(r)
	if err != nil {
		return "", err
	}
	q := r.URL.Query()
	state := q.Get("state")
	if state == "" || state != cookie(r, "go") {
		return "", errLate
	}
	is, err := take[asked](s, "go", state)
	if err != nil {
		return "", err
	}
	if is.Way != way.name || q.Get("code") == "" {
		return "refused", nil
	}
	who, err := s.whoAt(r.Context(), way, q.Get("code"), is.Verifier)
	if err != nil {
		return "", err
	}
	var known string
	err = s.db.QueryRow("SELECT account FROM ways WHERE way = ? AND subject = ?", who.Way, who.Subject).Scan(&known)
	if err != nil && !errors.Is(err, sql.ErrNoRows) {
		return "", err
	}
	switch {
	case is.Account != "":
		// It was asked for up to ten minutes ago: the device may have been taken off since.
		if mine, err := s.session(r); err != nil || mine.account != is.Account {
			return "", or(err, errOut)
		}
		if known != "" && known != is.Account {
			return "taken", nil
		}
		if known == "" {
			err = s.keepWay(r.Context(), is.Account, who)
		} else {
			err = nil
		}
		return "added", err
	case known != "":
		return "", s.enter(w, r, known)
	}
	token, err := s.hold("who", who)
	if err != nil {
		return "", err
	}
	setCookie(w, "who", token, int(wait.Seconds()))
	return "code", nil
}

// whoAt asks the provider itself, over its own HTTPS, so nothing of the answer came through the browser.
func (s *Server) whoAt(ctx context.Context, way *way, code, verifier string) (person, error) {
	away := no{http.StatusBadGateway, "provider"}
	ctx = context.WithValue(ctx, oauth2.HTTPClient, s.web)
	token, err := way.Exchange(ctx, code, oauth2.VerifierOption(verifier))
	if err != nil {
		return person{}, away
	}
	got, err := way.Client(ctx, token).Get(way.me)
	if err != nil {
		return person{}, away
	}
	defer got.Body.Close()
	var is struct {
		ID                        json.Number
		Login, Name, Sub, Picture string
		AvatarURL                 string `json:"avatar_url"`
	}
	if got.StatusCode != http.StatusOK || json.NewDecoder(io.LimitReader(got.Body, 1<<20)).Decode(&is) != nil {
		return person{}, away
	}
	who := person{way.name, is.Sub, clean(is.Name), is.Name, is.Picture}
	if way.name == "github" {
		who = person{way.name, is.ID.String(), clean(is.Login), first(is.Name, is.Login), is.AvatarURL}
	}
	if who.Subject == "" {
		return person{}, away
	}
	return who, nil
}

func (s *Server) keepWay(ctx context.Context, id string, who person) error {
	if _, err := s.run("INSERT INTO ways (way, subject, account, label, made) VALUES (?, ?, ?, ?, ?)", who.Way, who.Subject, id, who.Label, s.ms()); err != nil {
		return err
	}
	if is, err := s.account(id); err != nil || is.Photo != nil {
		return err
	}
	photo := s.photoAt(ctx, who.Photo)
	if photo == nil {
		return nil
	}
	_, err := s.run("UPDATE accounts SET photo = ?, photo_at = ? WHERE id = ?", photo, s.ms(), id)
	return err
}

var photoHosts = regexp.MustCompile(`^(avatars\.githubusercontent\.com|[a-z0-9-]+\.googleusercontent\.com)$`)

// photoAt takes one only from where the two keep them: the address came in an answer, and this server is who fetches it. A photo that does not
// come stops nobody.
func (s *Server) photoAt(ctx context.Context, address string) []byte {
	at, err := url.Parse(address)
	if err != nil || at.Scheme != "https" || !photoHosts.MatchString(at.Host) {
		return nil
	}
	ctx, cancel := context.WithTimeout(ctx, 5*time.Second)
	defer cancel()
	ask, err := http.NewRequestWithContext(ctx, http.MethodGet, address, nil)
	if err != nil {
		return nil
	}
	// It stays at that host.
	still := *s.web
	still.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
	got, err := still.Do(ask)
	if err != nil {
		return nil
	}
	defer got.Body.Close()
	photo, err := io.ReadAll(io.LimitReader(got.Body, photoMost+1))
	if err != nil || got.StatusCode != http.StatusOK || len(photo) > photoMost || photoType(photo) == "" {
		return nil
	}
	return photo
}

// ---- passkeys ----

// holder is a person as the passkeys know them: by the number of the account, which says nothing of who they are.
type holder struct {
	id, name string
	has      []webauthn.Credential
}

func (h holder) WebAuthnID() []byte                         { return []byte(h.id) }
func (h holder) WebAuthnName() string                       { return h.name }
func (h holder) WebAuthnDisplayName() string                { return h.name }
func (h holder) WebAuthnCredentials() []webauthn.Credential { return h.has }

func (s *Server) holder(id string) (holder, error) {
	is, err := s.account(id)
	if err != nil {
		return holder{}, err
	}
	has, err := all(s, "SELECT credential FROM passkeys WHERE account = ?", func(r *sql.Rows, c *webauthn.Credential) error {
		var b []byte
		return errors.Join(r.Scan(&b), json.Unmarshal(b, c))
	}, id)
	return holder{id, is.Name, has}, err
}

// making is a passkey under way. With no account there yet, Code is what makes it.
type making struct {
	Session        webauthn.SessionData
	ID, Name, Code string
	New            bool
}

func (s *Server) passkey(w http.ResponseWriter, r *http.Request) error {
	refused := no{http.StatusForbidden, "passkey"}
	sent, err := read[struct {
		Code, Name string
		Answer     json.RawMessage
	}](r)
	if err != nil {
		return err
	}
	wants := func(kind string, data, options any) error {
		token, err := s.hold(kind, data)
		if err != nil {
			return err
		}
		setCookie(w, "key", token, int(wait.Seconds()))
		return say(w, http.StatusOK, options)
	}

	switch r.PathValue("step") {
	case "ask":
		options, session, err := s.passkeys.BeginDiscoverableLogin(webauthn.WithUserVerification(protocol.VerificationRequired))
		if err != nil {
			return err
		}
		return wants("in", session, options.Response)

	case "in":
		session, err := take[webauthn.SessionData](s, "in", cookie(r, "key"))
		if err != nil {
			return err
		}
		answer, err := protocol.ParseCredentialRequestResponseBytes(sent.Answer)
		if err != nil {
			return refused
		}
		who, key, err := s.passkeys.ValidatePasskeyLogin(func(_, id []byte) (webauthn.User, error) { return s.holder(string(id)) }, session, answer)
		// A counter that went back is of a copy.
		if err != nil || key.Authenticator.CloneWarning {
			return refused
		}
		b, err := json.Marshal(key)
		if err != nil {
			return err
		}
		if _, err := s.run("UPDATE passkeys SET credential = ? WHERE id = ?", b, base64url.EncodeToString(key.ID)); err != nil {
			return err
		}
		if err := s.enter(w, r, string(who.WebAuthnID())); err != nil {
			return err
		}
		return done(w)

	case "new":
		is := making{ID: random(16), Name: clean(sent.Name), Code: sent.Code, New: true}
		who := holder{id: is.ID, name: is.Name}
		mine, err := s.session(r)
		switch {
		case err == nil:
			if who, err = s.holder(mine.account); err != nil {
				return err
			}
			is = making{ID: who.id}
		case !errors.Is(err, errOut):
			return err
		case is.Name == "":
			return no{http.StatusBadRequest, "name"}
		default:
			// Looked at now, so that nobody makes a passkey for nothing, and spent when it is kept.
			if opens, err := s.opens(is.Code, r); err != nil || opens.account != "" {
				return or(err, no{http.StatusForbidden, "code"})
			}
		}
		options, session, err := s.passkeys.BeginRegistration(who,
			webauthn.WithExclusions(webauthn.Credentials(who.has).CredentialDescriptors()),
			webauthn.WithConveyancePreference(protocol.PreferNoAttestation),
			webauthn.WithAuthenticatorSelection(protocol.AuthenticatorSelection{ResidentKey: protocol.ResidentKeyRequirementRequired, RequireResidentKey: protocol.ResidentKeyRequired(), UserVerification: protocol.VerificationRequired}))
		if err != nil {
			return err
		}
		is.Session = *session
		return wants("new", is, options.Response)

	case "keep":
		is, err := take[making](s, "new", cookie(r, "key"))
		if err != nil {
			return err
		}
		answer, err := protocol.ParseCredentialCreationResponseBytes(sent.Answer)
		if err != nil {
			return refused
		}
		key, err := s.passkeys.CreateCredential(holder{id: is.ID, name: is.Name}, is.Session, answer)
		if err != nil {
			return refused
		}
		b, err := json.Marshal(key)
		if err != nil {
			return err
		}
		if !is.New {
			if mine, err := s.session(r); err != nil || mine.account != is.ID {
				return or(err, errOut)
			}
			return s.keepKey(w, r, is.ID, key.ID, b)
		}
		opens, err := s.opens(is.Code, r)
		if err != nil {
			return err
		}
		if err := s.makes(opens, is.ID, is.Name); err != nil {
			return err
		}
		if err := s.enter(w, r, is.ID); err != nil {
			return err
		}
		return s.keepKey(w, r, is.ID, key.ID, b)
	}
	return no{http.StatusNotFound, "gone"}
}

func (s *Server) keepKey(w http.ResponseWriter, r *http.Request, account string, id, key []byte) error {
	new, err := s.run("INSERT INTO passkeys (id, account, credential, label, made) VALUES (?, ?, ?, ?, ?) ON CONFLICT DO NOTHING", base64url.EncodeToString(id), account, key, device(r), s.ms())
	if err != nil || !new {
		return or(err, no{http.StatusConflict, "taken"})
	}
	return done(w)
}

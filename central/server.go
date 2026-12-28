package main

import (
	"crypto/subtle"
	"database/sql"
	"embed"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"log"
	"net"
	"net/http"
	"net/url"
	"strings"
	"sync"
	"time"

	"github.com/go-webauthn/webauthn/webauthn"
	_ "modernc.org/sqlite"
)

//go:embed page
var page embed.FS

// The page of a guest draws somebody's page (page/v/mirror.js): its looks, letters and pictures are taken, and still no code but its own. The
// same is in scripts/site-deploy.sh.
const guestPolicy = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline' https:; font-src 'self' blob: data: https:; img-src 'self' blob: data: https:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"

type Config struct {
	// Address is https://host, as the browser says it.
	Address string
	// Front is the address of the pages, when something else has them and asks this server for the rest (`site/worker.js`). It proves that it is
	// that one with FrontKey.
	Front, FrontKey string
	// Views is the address of the apps that are shared (`site.go`), which comes here by the same way as Front. Without one, nobody opens them.
	Views string
	File  string
	// Setup opens the first account, which is the owner's, and nothing after it.
	Setup          string
	GitHub, Google Keys
	// Web is the folder with the page of Moe.
	Web string
}

type Server struct {
	http.Handler
	address  string
	front    string
	frontKey string
	views    string
	sites    sites
	setup    string
	db       *sql.DB
	offered  []*way
	passkeys *webauthn.WebAuthn
	// The next three are other ones in the tests.
	now  func() time.Time
	from func(*http.Request) string
	web  *http.Client

	mu    sync.Mutex
	wrong map[string]tries
	mesh  *mesh
}

func New(c Config) (*Server, error) {
	at, err := url.Parse(c.Address)
	if err != nil || at.Host == "" || at.Scheme+"://"+at.Host != c.Address {
		return nil, errors.New("MOE_ADDRESS is only https:// and the host people open, with nothing after it")
	}
	origins := []string{c.Address}
	if c.Front != "" {
		pages, err := url.Parse(c.Front)
		if err != nil || pages.Host == "" || pages.Scheme+"://"+pages.Host != c.Front || len(c.FrontKey) < 32 {
			return nil, errors.New("MOE_FRONT is only https:// and a host, and needs a MOE_FRONT_KEY of 32 letters or more")
		}
		origins = append(origins, c.Front)
	}
	if at, err := url.Parse(c.Views); c.Views != "" && (err != nil || at.Host == "" || at.Scheme+"://"+at.Host != c.Views || c.Front == "") {
		return nil, errors.New("MOE_APPS is only https:// and a host of its own, and comes by the server of MOE_FRONT")
	}
	if len(c.Setup) > 40 {
		return nil, errors.New("MOE_SETUP is longer than the field it is typed in: 40 letters at most")
	}
	db, err := open(c.File)
	if err != nil {
		return nil, fmt.Errorf("the store: %w", err)
	}
	passkeys, err := webauthn.New(&webauthn.Config{RPID: at.Hostname(), RPDisplayName: "Moe", RPOrigins: origins})
	if err != nil {
		return nil, err
	}
	s := &Server{
		address: c.Address, front: c.Front, frontKey: c.FrontKey, views: c.Views, sites: sites{all: map[string]*site{}}, setup: letters(c.Setup), db: db, passkeys: passkeys, offered: offered(c),
		now: time.Now, web: &http.Client{Timeout: 10 * time.Second}, wrong: map[string]tries{}, mesh: newMesh(),
		from: func(r *http.Request) string {
			host, _, _ := net.SplitHostPort(r.RemoteAddr)
			return host
		},
	}
	s.Handler = s.door(at.Host, c.Web)
	return s, nil
}

// fronted is whether it came by the server of the pages, which is who may say whom it is for.
func (s *Server) fronted(r *http.Request) bool {
	return s.front != "" && subtle.ConstantTimeCompare([]byte(r.Header.Get("X-Moe-Front")), []byte(s.frontKey)) == 1
}

// no is what is refused, with the word that the page translates.
type no struct {
	status int
	word   string
}

func (n no) Error() string { return n.word }

// or is what broke, when something did, and else what is refused: a store that fails is not a thing that is not there.
func or(err error, is no) error {
	if err != nil {
		return err
	}
	return is
}

type handler func(http.ResponseWriter, *http.Request) error

func (h handler) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	err := h(w, r)
	if err == nil {
		return
	}
	var is no
	if big := new(http.MaxBytesError); errors.As(err, &big) {
		is = no{http.StatusRequestEntityTooLarge, "big"}
	} else if !errors.As(err, &is) {
		log.Printf("%s %s broke: %v", r.Method, r.Pattern, err)
		is = no{http.StatusInternalServerError, "broken"}
	}
	_ = say(w, is.status, map[string]string{"no": is.word})
}

func say(w http.ResponseWriter, status int, body any) error {
	w.Header().Set("Content-Type", "application/json")
	w.Header().Set("Cache-Control", "no-store")
	w.WriteHeader(status)
	return json.NewEncoder(w).Encode(body)
}

func done(w http.ResponseWriter) error { return say(w, http.StatusOK, struct{}{}) }

func read[T any](r *http.Request) (T, error) {
	var is T
	err := json.NewDecoder(r.Body).Decode(&is)
	if big := new(http.MaxBytesError); err != nil && !errors.As(err, &big) {
		err = no{http.StatusBadRequest, "json"}
	}
	return is, err
}

func (s *Server) door(host, web string) http.Handler {
	mux := http.NewServeMux()
	files, _ := fs.Sub(page, "page")
	mux.Handle("GET /", http.FileServerFS(files))
	mux.HandleFunc("GET /account", func(w http.ResponseWriter, r *http.Request) { http.ServeFileFS(w, r, files, "account.html") })
	if s.front != "" {
		// The links of a machine and of an invite lead here, and what they carry is after the `#`, which goes along.
		mux.HandleFunc("GET /{$}", func(w http.ResponseWriter, r *http.Request) {
			http.Redirect(w, r, s.front+"/account?"+r.URL.RawQuery, http.StatusFound)
		})
		// The passkeys are of this address, and the pages of the other may ask for them.
		mux.HandleFunc("GET /.well-known/webauthn", func(w http.ResponseWriter, _ *http.Request) {
			_ = say(w, http.StatusOK, map[string][]string{"origins": {s.front}})
		})
	}

	on := func(pattern string, h handler) { mux.Handle(pattern, h) }
	for _, pattern := range []string{"GET /app", "GET /app.json", "GET /assets/", "GET /sw.js"} {
		on(pattern, s.webFrom(web))
	}
	// Its address before: a phone may have it on its first screen. What is after the `#` goes along by itself.
	mux.Handle("GET /web", http.RedirectHandler("/app", http.StatusPermanentRedirect))
	on("GET /go/{way}", s.goTo)
	on("GET /back/{way}", s.back)
	on("POST /api/join", s.join)
	on("POST /api/passkey/{step}", s.passkey)
	on("GET /api/me", s.me)
	on("GET /v1/ask", s.ask)
	on("GET /v1/link", s.link)
	on("GET /v1/link/{call}", s.answer)
	on("GET /v1/to/{path...}", s.to)
	on("GET /v1/view/{id}", s.view)
	on("GET /v1/name/{id}", s.name)
	on("GET /api/views", s.whereSites)

	in := func(pattern string, h func(http.ResponseWriter, *http.Request, session) error) {
		on(pattern, func(w http.ResponseWriter, r *http.Request) error {
			mine, err := s.session(r)
			if err != nil {
				return err
			}
			return h(w, r, mine)
		})
	}
	in("GET /photo/{id}", s.photo)
	in("POST /api/out", func(w http.ResponseWriter, _ *http.Request, mine session) error { return s.leave(w, mine, mine.id) })
	in("PATCH /api/me", func(w http.ResponseWriter, r *http.Request, mine session) error { return s.rename(w, r, mine.account) })
	in("PUT /api/me/photo", func(w http.ResponseWriter, r *http.Request, mine session) error {
		return s.setPhoto(w, r, mine.account)
	})
	in("DELETE /api/me/photo", func(w http.ResponseWriter, r *http.Request, mine session) error {
		return s.setPhoto(w, r, mine.account)
	})
	in("DELETE /api/ways/{id}", s.forget("ways", "way"))
	in("DELETE /api/passkeys/{id}", s.forget("passkeys", "id"))
	in("DELETE /api/devices/{id}", func(w http.ResponseWriter, r *http.Request, mine session) error {
		return s.leave(w, mine, r.PathValue("id"))
	})
	in("PATCH /api/devices/{id}", s.nameDevice)
	in("GET /api/machines/asked/{code}", s.whichMachine)
	in("POST /api/machines/asked/{code}", s.addMachine)
	in("DELETE /api/machines/{id}", s.dropMachine)
	in("PATCH /api/machines/{id}", func(w http.ResponseWriter, r *http.Request, mine session) error {
		name, err := newName(r)
		if err == nil {
			err = s.nameMachine(mine.account, r.PathValue("id"), name)
		}
		if err != nil {
			return err
		}
		return done(w)
	})

	owner := func(pattern string, h handler) {
		in(pattern, func(w http.ResponseWriter, r *http.Request, mine session) error {
			if is, err := s.account(mine.account); err != nil || !is.Owner {
				return or(err, no{http.StatusForbidden, "owner"})
			}
			return h(w, r)
		})
	}
	// The owner's own account is changed as anybody's is, and is never ended or opened from the list.
	other := func(pattern string, h func(http.ResponseWriter, *http.Request, string) error) {
		owner(pattern, func(w http.ResponseWriter, r *http.Request) error {
			is, err := s.account(r.PathValue("id"))
			if err == nil && is.Owner {
				err = no{http.StatusForbidden, "owner"}
			}
			if err != nil {
				return err
			}
			return h(w, r, is.ID)
		})
	}
	owner("GET /api/accounts", s.accounts)
	owner("POST /api/accounts", s.ready)
	owner("POST /api/invites", func(w http.ResponseWriter, _ *http.Request) error { return s.give(w, nil) })
	owner("DELETE /api/codes/{id}", s.endCode)
	other("POST /api/accounts/{id}/code", func(w http.ResponseWriter, _ *http.Request, id string) error { return s.give(w, &id) })
	other("PATCH /api/accounts/{id}", s.rename)
	other("PUT /api/accounts/{id}/photo", s.setPhoto)
	other("DELETE /api/accounts/{id}/photo", s.setPhoto)
	other("DELETE /api/accounts/{id}", s.erase)

	// A page of somebody else's may send a form here with the person's cookie, and the browser says where it is.
	ours := http.NewCrossOriginProtection()
	if s.front != "" {
		_ = ours.AddTrustedOrigin(s.front)
	}
	ours.SetDenyHandler(handler(func(http.ResponseWriter, *http.Request) error { return no{http.StatusForbidden, "origin"} }))
	inside := ours.Handler(mux)

	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		// Asked by who hosts it, with a host name of its own.
		if r.URL.Path == "/health" {
			return
		}
		// Before everything that is of the accounts: what is there is somebody's app.
		if s.views != "" && r.Header.Get("X-Moe-View") != "" && s.fronted(r) {
			s.atSite(w, r)
			return
		}
		if r.Host != host {
			http.NotFound(w, r)
			return
		}
		h := w.Header()
		h.Set("Content-Security-Policy", "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob:; connect-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'")
		if strings.HasPrefix(r.URL.Path, "/v/") {
			rules := guestPolicy
			if s.views != "" {
				rules += "; frame-src " + s.views
			}
			h.Set("Content-Security-Policy", rules)
		}
		h.Set("Strict-Transport-Security", "max-age=31536000")
		h.Set("X-Content-Type-Options", "nosniff")
		h.Set("Referrer-Policy", "no-referrer")
		h.Set("Cache-Control", "no-cache")
		// Nothing here is bigger than a photo.
		r.Body = http.MaxBytesReader(w, r.Body, photoMost)
		inside.ServeHTTP(w, r)
	})
}

package main

import (
	"bytes"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"net/url"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/descope/virtualwebauthn"
)

const (
	at    = "https://moe.test"
	setup = "setup-code-of-the-owner"
	mac   = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/27.0 Safari/605.1.15"
)

var png, _ = base64.StdEncoding.DecodeString("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")

// outside is GitHub and Google: who presses there is who the test says.
type outside struct {
	mu       sync.Mutex
	people   map[string]string // the code they give back, and who it is of
	verifier map[string]string
	photos   []string
	down     bool
}

func (o *outside) RoundTrip(r *http.Request) (*http.Response, error) {
	o.mu.Lock()
	defer o.mu.Unlock()
	if o.down {
		return nil, errors.New("no network")
	}
	say := func(status int, kind, body string) (*http.Response, error) {
		return &http.Response{StatusCode: status, Header: http.Header{"Content-Type": {kind}}, Body: io.NopCloser(strings.NewReader(body)), Request: r}, nil
	}
	switch r.URL.Host {
	case "github.com", "oauth2.googleapis.com":
		_ = r.ParseForm()
		if o.people[r.Form.Get("code")] == "" || hash(r.Form.Get("code_verifier")) != o.verifier[r.Form.Get("code")] {
			return say(400, "application/json", `{"error":"bad_verification_code"}`)
		}
		return say(200, "application/json", fmt.Sprintf(`{"access_token":%q,"token_type":"bearer"}`, r.Form.Get("code")))
	case "api.github.com", "openidconnect.googleapis.com":
		return say(200, "application/json", o.people[strings.TrimPrefix(r.Header.Get("Authorization"), "Bearer ")])
	}
	o.photos = append(o.photos, r.URL.String())
	return say(200, "image/png", string(png))
}

type world struct {
	*testing.T
	s    *Server
	out  *outside
	time time.Time
	file string
}

func start(t *testing.T) *world {
	w := &world{T: t, out: &outside{people: map[string]string{}, verifier: map[string]string{}}, time: time.UnixMilli(1_800_000_000_000), file: filepath.Join(t.TempDir(), "c.db")}
	s, err := New(Config{Address: at, File: w.file, Setup: setup, GitHub: Keys{"hub-id", "hub-secret"}, Google: Keys{"goo-id", "goo-secret"}})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { s.db.Close() })
	s.now, s.web = func() time.Time { return w.time }, &http.Client{Transport: w.out}
	w.s = s
	return w
}

// browser keeps cookies, and sends what a browser sends.
type browser struct {
	*world
	cookies map[string]string
	from    string
}

func (w *world) browser() *browser {
	return &browser{w, map[string]string{}, "10.0.0.1:1"}
}

func (b *browser) send(method, path string, body []byte, more ...string) *httptest.ResponseRecorder {
	b.Helper()
	r := httptest.NewRequest(method, at+path, bytes.NewReader(body))
	r.RemoteAddr = b.from
	r.Header.Set("Origin", at)
	r.Header.Set("Sec-Fetch-Site", "same-origin")
	r.Header.Set("User-Agent", mac)
	for i := 0; i < len(more); i += 2 {
		r.Header.Set(more[i], more[i+1])
	}
	for k, v := range b.cookies {
		r.AddCookie(&http.Cookie{Name: k, Value: v})
	}
	got := httptest.NewRecorder()
	b.s.ServeHTTP(got, r)
	for _, c := range got.Result().Cookies() {
		if !c.Secure || !c.HttpOnly || c.Path != "/" || c.Domain != "" || c.SameSite != http.SameSiteLaxMode {
			b.Errorf("the cookie %s is not kept to this site: %+v", c.Name, c)
		}
		if b.cookies[c.Name] = c.Value; c.MaxAge < 0 {
			delete(b.cookies, c.Name)
		}
	}
	return got
}

// ask wants this status, and gives what was said.
func (b *browser) ask(status int, method, path string, body any) map[string]any {
	b.Helper()
	sent, _ := json.Marshal(body)
	got := b.send(method, path, sent)
	if got.Code != status {
		b.Fatalf("%s %s: %d %s, not %d", method, path, got.Code, got.Body, status)
	}
	var is map[string]any
	_ = json.Unmarshal(got.Body.Bytes(), &is)
	return is
}

func (b *browser) refused(status int, word, method, path string, body any) {
	b.Helper()
	if is := b.ask(status, method, path, body); is["no"] != word {
		b.Fatalf("%s %s: refused with %v, not %q", method, path, is["no"], word)
	}
}

// goes presses the button of a provider and comes back as this person. It gives what the page is told.
func (b *browser) goes(way, who string) string {
	b.Helper()
	return b.comes(way, who, b.leaves(way))
}

func (b *browser) leaves(way string) url.Values {
	b.Helper()
	got := b.send("GET", "/go/"+way, nil)
	to, err := url.Parse(got.Header().Get("Location"))
	if got.Code != 302 || err != nil || to.Scheme != "https" || to.Query().Get("code_challenge_method") != "S256" || to.Query().Get("redirect_uri") != at+"/back/"+way {
		b.Fatalf("it went to %q (%d)", got.Header().Get("Location"), got.Code)
	}
	return to.Query()
}

func (b *browser) comes(way, who string, q url.Values) string {
	b.Helper()
	code := random(6)
	b.out.mu.Lock()
	b.out.people[code], b.out.verifier[code] = who, q.Get("code_challenge")
	b.out.mu.Unlock()
	got := b.send("GET", "/back/"+way+"?"+url.Values{"state": {q.Get("state")}, "code": {code}}.Encode(), nil)
	return strings.TrimPrefix(got.Header().Get("Location"), "/account")
}

func hub(id int, login string) string {
	return fmt.Sprintf(`{"id":%d,"login":%q,"name":"","avatar_url":"https://avatars.githubusercontent.com/u/%d"}`, id, login, id)
}

func goo(id, name string) string {
	return fmt.Sprintf(`{"sub":%q,"name":%q,"picture":"https://evil.example/p.png"}`, id, name)
}

func (w *world) owner() *browser {
	b := w.browser()
	b.goes("github", hub(1, "owner"))
	b.ask(200, "POST", "/api/join", map[string]string{"code": setup})
	return b
}

func (b *browser) name() any {
	b.Helper()
	if is, _ := b.ask(200, "GET", "/api/me", nil)["account"].(map[string]any); is != nil {
		return is["name"]
	}
	return nil
}

func TestTheSetupCodeMakesTheOwnerAndNobodyElse(t *testing.T) {
	w := start(t)
	w.browser().refused(401, "out", "GET", "/api/accounts", nil)
	owner := w.owner()
	is := owner.ask(200, "GET", "/api/me", nil)
	if a := is["account"].(map[string]any); a["owner"] != true || a["name"] != "owner" || a["photo"] == nil {
		t.Fatalf("%v", is)
	}
	b := w.browser()
	if said := b.goes("github", hub(2, "other")); said != "?said=code" {
		t.Fatal(said)
	}
	b.refused(403, "code", "POST", "/api/join", map[string]string{"code": setup})
	if b.name() != nil {
		t.Fatal("came in without an invite")
	}
}

func TestAnInviteMakesOneAccountAlsoWhenManyTypeItAtOnce(t *testing.T) {
	w := start(t)
	code := w.owner().ask(201, "POST", "/api/invites", nil)["code"].(string)
	var all []*browser
	for i := range 8 {
		b := w.browser()
		b.goes("github", hub(100+i, fmt.Sprint("p", i)))
		all = append(all, b)
	}
	var wait sync.WaitGroup
	in := make([]int, len(all))
	for i, b := range all {
		wait.Go(func() {
			sent, _ := json.Marshal(map[string]string{"code": strings.ToLower(code[:5]) + "-" + code[5:]})
			in[i] = b.send("POST", "/api/join", sent).Code
		})
	}
	wait.Wait()
	n := map[int]int{}
	for _, c := range in {
		n[c]++
	}
	if n[200] != 1 || n[403] != 7 {
		t.Fatalf("%v", n)
	}
}

func TestWhoIsKnownComesInAgainByTheirNumberAndNotByTheirName(t *testing.T) {
	w := start(t)
	w.owner()
	b := w.browser()
	if said := b.goes("github", hub(1, "another-login")); said != "" || b.name() != "owner" {
		t.Fatal(said, b.name())
	}
	// The login that was the owner's, now of somebody else.
	if b := w.browser(); b.goes("github", hub(9, "owner")) != "?said=code" || b.name() != nil {
		t.Fatal("the name opened the account")
	}
	// The same number at another place is another person.
	if b := w.browser(); b.goes("google", goo("1", "owner")) != "?said=code" {
		t.Fatal("the number of GitHub opened by Google")
	}
}

func TestTheWayBackIsOfThisBrowserThisAskAndOnce(t *testing.T) {
	w := start(t)
	w.owner()
	b, other := w.browser(), w.browser()
	q := b.leaves("github")
	if said := other.comes("github", hub(1, "owner"), q); said != "?said=late" || other.name() != nil {
		t.Fatal("another browser came in: ", said)
	}
	if said := b.comes("google", goo("1", "owner"), q); said != "?said=refused" {
		t.Fatal(said)
	}
	q = b.leaves("github")
	w.time = w.time.Add(11 * time.Minute)
	if said := b.comes("github", hub(1, "owner"), q); said != "?said=late" {
		t.Fatal(said)
	}
	q = b.leaves("github")
	state := b.cookies["__Host-go"]
	if said := b.comes("github", hub(1, "owner"), q); said != "" {
		t.Fatal(said)
	}
	b.cookies["__Host-go"] = state
	if said := b.comes("github", hub(1, "owner"), q); said != "?said=late" {
		t.Fatal("it worked twice: ", said)
	}
	w.out.down = true
	if said := w.browser().goes("github", hub(1, "owner")); said != "?said=provider" {
		t.Fatal(said)
	}
}

func TestMoreWaysInAreAddedByWhoIsInAndTheLastOneStays(t *testing.T) {
	w := start(t)
	owner := w.owner()
	owner.refused(409, "last", "DELETE", "/api/ways/github", nil)
	if said := owner.goes("google", goo("g", "Owner")); said != "?said=added" {
		t.Fatal(said)
	}
	code := owner.ask(201, "POST", "/api/invites", nil)["code"]
	b := w.browser()
	b.goes("github", hub(2, "b"))
	b.ask(200, "POST", "/api/join", map[string]any{"code": code})
	if said := b.goes("google", goo("g", "Owner")); said != "?said=taken" || b.name() != "b" {
		t.Fatal(said, b.name())
	}
	// Taken off while its owner was at Google: what comes back adds nothing.
	q := b.leaves("google")
	b.ask(200, "POST", "/api/out", nil)
	if said := b.comes("google", goo("new", "b"), q); said != "?said=out" {
		t.Fatal(said)
	}
	owner.ask(200, "DELETE", "/api/ways/github", nil)
	if again := w.browser(); again.goes("google", goo("g", "x")) != "" || again.name() != "owner" {
		t.Fatal("the way that was added does not open")
	}
	for _, photo := range w.out.photos {
		if !strings.HasPrefix(photo, "https://avatars.githubusercontent.com/") {
			t.Fatal("it fetched ", photo)
		}
	}
}

// key is a phone with a finger on it.
type key struct {
	site virtualwebauthn.RelyingParty
	auth virtualwebauthn.Authenticator
	cred virtualwebauthn.Credential
}

func newKey() *key {
	return &key{virtualwebauthn.RelyingParty{Name: "Moe", ID: "moe.test", Origin: at}, virtualwebauthn.NewAuthenticator(), virtualwebauthn.NewCredential(virtualwebauthn.KeyTypeEC2)}
}

func (b *browser) makes(k *key, asked map[string]string) (int, map[string]any) {
	b.Helper()
	options, _ := json.Marshal(map[string]any{"publicKey": b.ask(200, "POST", "/api/passkey/new", asked)})
	is, err := virtualwebauthn.ParseAttestationOptions(string(options))
	if err != nil {
		b.Fatal(err)
	}
	k.auth.Options.UserHandle = []byte(is.UserID)
	k.auth.AddCredential(k.cred)
	return b.answers("keep", virtualwebauthn.CreateAttestationResponse(k.site, k.auth, k.cred, *is))
}

func (b *browser) shows(k *key) (int, map[string]any) {
	b.Helper()
	options, _ := json.Marshal(map[string]any{"publicKey": b.ask(200, "POST", "/api/passkey/ask", struct{}{})})
	is, err := virtualwebauthn.ParseAssertionOptions(string(options))
	if err != nil {
		b.Fatal(err)
	}
	k.cred.Counter++
	return b.answers("in", virtualwebauthn.CreateAssertionResponse(k.site, k.auth, k.cred, *is))
}

func (b *browser) answers(step, answer string) (int, map[string]any) {
	sent, _ := json.Marshal(map[string]any{"answer": json.RawMessage(answer)})
	got := b.send("POST", "/api/passkey/"+step, sent)
	var is map[string]any
	_ = json.Unmarshal(got.Body.Bytes(), &is)
	return got.Code, is
}

func TestAPasskeyMakesAnAccountWithACodeAndOpensIt(t *testing.T) {
	w := start(t)
	owner := w.owner()
	b, k := w.browser(), newKey()
	b.refused(403, "code", "POST", "/api/passkey/new", map[string]string{"name": "Ana", "code": "AAAAAAAAAA"})
	code := owner.ask(201, "POST", "/api/invites", nil)["code"].(string)
	b.refused(400, "name", "POST", "/api/passkey/new", map[string]string{"name": " ", "code": code})
	if is := b.ask(200, "POST", "/api/join", map[string]string{"code": code}); is["choose"] != true {
		t.Fatal(is)
	}
	if status, is := b.makes(k, map[string]string{"name": "Ana", "code": code}); status != 200 || b.name() != "Ana" {
		t.Fatal(status, is)
	}
	w.browser().refused(403, "code", "POST", "/api/passkey/new", map[string]string{"name": "Bia", "code": code})

	again := w.browser()
	if status, is := again.shows(k); status != 200 || again.name() != "Ana" {
		t.Fatal(status, is)
	}
	if status, _ := w.browser().shows(newKey()); status != 403 {
		t.Fatal("a key that nobody has came in: ", status)
	}
	// Of a page that only looks like this one.
	far := *k
	far.site.Origin = "https://moe.test.evil.example"
	if status, _ := w.browser().shows(&far); status != 403 {
		t.Fatal("another site came in: ", status)
	}
	k.auth.Options.UserNotVerified = true
	if status, _ := w.browser().shows(k); status != 403 {
		t.Fatal("no finger, and it came in: ", status)
	}
}

func TestAPasskeyAnswersOneAsk(t *testing.T) {
	w := start(t)
	owner, k := w.owner(), newKey()
	if status, is := owner.makes(k, map[string]string{}); status != 200 {
		t.Fatal(status, is)
	}
	b := w.browser()
	options, _ := json.Marshal(map[string]any{"publicKey": b.ask(200, "POST", "/api/passkey/ask", struct{}{})})
	is, _ := virtualwebauthn.ParseAssertionOptions(string(options))
	k.cred.Counter++
	answer, held := virtualwebauthn.CreateAssertionResponse(k.site, k.auth, k.cred, *is), b.cookies["__Host-key"]
	if status, _ := b.answers("in", answer); status != 200 {
		t.Fatal(status)
	}
	b.cookies["__Host-key"] = held
	if status, is := b.answers("in", answer); status != 400 || is["no"] != "late" {
		t.Fatal("it worked twice: ", status, is)
	}
	other := w.browser()
	other.ask(200, "POST", "/api/passkey/ask", struct{}{})
	if status, _ := other.answers("in", answer); status != 403 {
		t.Fatal("the answer to another ask came in: ", status)
	}
	// With a passkey, GitHub is no longer the last way.
	owner.ask(200, "DELETE", "/api/ways/github", nil)
	owner.refused(409, "last", "DELETE", "/api/passkeys/"+base64url.EncodeToString(k.cred.ID), nil)
}

func TestADeviceIsTakenOffAndAnOldOneFallsByItself(t *testing.T) {
	w := start(t)
	a := w.owner()
	b := w.browser()
	b.goes("github", hub(1, "owner"))
	list := a.ask(200, "GET", "/api/me", nil)["devices"].([]any)
	if first := list[0].(map[string]any); len(list) != 2 || first["here"] != true || first["label"] != "Mac, Safari" {
		t.Fatal(list)
	}
	a.ask(200, "DELETE", "/api/devices/"+list[1].(map[string]any)["id"].(string), nil)
	b.refused(401, "out", "PATCH", "/api/me", map[string]string{"name": "x"})
	w.time = w.time.Add(60 * 24 * time.Hour)
	if a.name() != "owner" {
		t.Fatal("a device in use fell")
	}
	w.time = w.time.Add(91 * 24 * time.Hour)
	if a.name() != nil {
		t.Fatal("a device of three months ago is in")
	}
}

func TestAReadyUserIsShownToManyUntilTheOwnerEndsIt(t *testing.T) {
	w := start(t)
	owner := w.owner()
	made := owner.ask(201, "POST", "/api/accounts", map[string]string{"name": "  Maria \n da  Silva "})
	id, code := made["account"].(string), made["code"].(string)
	if got := owner.send("PUT", "/api/accounts/"+id+"/photo", png); got.Code != 200 {
		t.Fatal(got.Code, got.Body)
	}
	one, two := w.browser(), w.browser()
	for _, b := range []*browser{one, two} {
		b.ask(200, "POST", "/api/join", map[string]string{"code": code})
		if b.name() != "Maria da Silva" {
			t.Fatal(b.name())
		}
	}
	one.refused(403, "owner", "GET", "/api/accounts", nil)
	accounts := owner.ask(200, "GET", "/api/accounts", nil)["accounts"].([]any)
	maria := accounts[1].(map[string]any)
	codes := maria["codes"].([]any)
	if len(accounts) != 2 || maria["photo"] == nil || len(codes) != 1 {
		t.Fatal(accounts)
	}
	owner.ask(200, "DELETE", "/api/codes/"+codes[0].(map[string]any)["id"].(string), nil)
	w.browser().refused(403, "code", "POST", "/api/join", map[string]string{"code": code})
	if one.name() != "Maria da Silva" {
		t.Fatal("ending the code put out who was in")
	}
	owner.ask(200, "DELETE", "/api/accounts/"+id, nil)
	if one.name() != nil || two.name() != nil {
		t.Fatal("the account is gone and they are in")
	}
	late := owner.ask(201, "POST", "/api/accounts", map[string]string{"name": "João"})["code"]
	w.time = w.time.Add(8 * 24 * time.Hour)
	w.browser().refused(403, "code", "POST", "/api/join", map[string]any{"code": late})
}

func TestNobodyButTheOwnerReachesThePanel(t *testing.T) {
	w := start(t)
	owner := w.owner()
	made := owner.ask(201, "POST", "/api/accounts", map[string]string{"name": "Demo"})
	b := w.browser()
	b.ask(200, "POST", "/api/join", map[string]any{"code": made["code"]})
	self := made["account"].(string)
	boss := owner.ask(200, "GET", "/api/me", nil)["account"].(map[string]any)["id"].(string)
	for _, is := range []string{"GET /api/accounts", "POST /api/accounts", "POST /api/invites", "DELETE /api/codes/x", "POST /api/accounts/%s/code", "PATCH /api/accounts/%s", "PUT /api/accounts/%s/photo", "DELETE /api/accounts/%s/photo", "DELETE /api/accounts/%s"} {
		method, path, _ := strings.Cut(is, " ")
		for _, id := range []string{self, boss} {
			path := strings.ReplaceAll(path, "%s", id)
			b.refused(403, "owner", method, path, map[string]string{"name": "x"})
			w.browser().refused(401, "out", method, path, map[string]string{"name": "x"})
		}
		// Not even the owner gives a code to the owner's account, or ends it.
		if strings.Contains(path, "%s") {
			owner.refused(403, "owner", method, strings.ReplaceAll(path, "%s", boss), map[string]string{"name": "x"})
		}
	}
	if got := b.send("GET", "/photo/"+boss, nil); got.Code != 404 {
		t.Fatal("the owner's photo is seen by others: ", got.Code)
	}
}

func TestWrongCodesEndForWhoTriesThem(t *testing.T) {
	w := start(t)
	owner := w.owner()
	b := w.browser()
	b.from = "10.9.9.9:1"
	for range wrongMost {
		b.refused(403, "code", "POST", "/api/join", map[string]string{"code": "ZZZZZZZZZZ"})
	}
	code := owner.ask(201, "POST", "/api/accounts", map[string]string{"name": "Demo"})["code"]
	b.refused(429, "wait", "POST", "/api/join", map[string]any{"code": code})
	w.browser().ask(200, "POST", "/api/join", map[string]any{"code": code})
	w.time = w.time.Add(61 * time.Minute)
	b.ask(200, "POST", "/api/join", map[string]any{"code": code})
}

func TestAnotherSiteOrHostDoesNothing(t *testing.T) {
	w := start(t)
	owner := w.owner()
	body := []byte(`{"name":"hacked"}`)
	for _, more := range [][]string{{"Sec-Fetch-Site", "cross-site"}, {"Sec-Fetch-Site", "same-site"}, {"Sec-Fetch-Site", "", "Origin", "https://evil.example"}, {"Sec-Fetch-Site", "", "Origin", "null"}} {
		if got := owner.send("PATCH", "/api/me", body, more...); got.Code != 403 || !strings.Contains(got.Body.String(), "origin") {
			t.Fatal(more, got.Code, got.Body)
		}
	}
	r := httptest.NewRequest("GET", "https://other.example/", nil)
	got := httptest.NewRecorder()
	w.s.ServeHTTP(got, r)
	if got.Code != 404 {
		t.Fatal(got.Code)
	}
	if owner.name() != "owner" {
		t.Fatal(owner.name())
	}
	page := w.browser().send("GET", "/account", nil)
	if page.Code != 200 || !strings.Contains(page.Header().Get("Content-Security-Policy"), "default-src 'none'") || !strings.Contains(page.Body.String(), "app.js") {
		t.Fatal(page.Code, page.Header())
	}
}

func TestAPhotoIsAPhotoAndNotTooBig(t *testing.T) {
	w := start(t)
	owner := w.owner()
	id := owner.ask(200, "GET", "/api/me", nil)["account"].(map[string]any)["id"].(string)
	for _, is := range []struct {
		status int
		body   []byte
	}{{415, []byte(`<svg xmlns="http://www.w3.org/2000/svg"><script/></svg>`)}, {415, nil}, {413, append(png, make([]byte, photoMost)...)}, {200, png}} {
		if got := owner.send("PUT", "/api/me/photo", is.body); got.Code != is.status {
			t.Fatal(got.Code, got.Body, "not", is.status)
		}
	}
	got := owner.send("GET", "/photo/"+id, nil)
	if got.Code != 200 || got.Header().Get("Content-Type") != "image/png" || got.Header().Get("X-Content-Type-Options") != "nosniff" || !bytes.Equal(got.Body.Bytes(), png) {
		t.Fatal(got.Code, got.Header())
	}
	owner.ask(200, "DELETE", "/api/me/photo", nil)
	if got := owner.send("GET", "/photo/"+id, nil); got.Code != 404 {
		t.Fatal(got.Code)
	}
}

// Whoever takes the file of the store cannot come in with what is in it.
func TestTheStoreHasNoSecret(t *testing.T) {
	w := start(t)
	owner := w.owner()
	code := owner.ask(201, "POST", "/api/invites", nil)["code"].(string)
	b := w.browser()
	b.leaves("github")
	if _, err := w.s.db.Exec("PRAGMA wal_checkpoint(TRUNCATE)"); err != nil {
		t.Fatal(err)
	}
	kept, err := os.ReadFile(w.file)
	if err != nil {
		t.Fatal(err)
	}
	for name, secret := range map[string]string{"session": owner.cookies["__Host-moe"], "invite": code, "state": b.cookies["__Host-go"], "GitHub's": "hub-secret"} {
		if secret == "" || bytes.Contains(kept, []byte(secret)) {
			t.Errorf("the %s is in the store as it is, or was not there to look for", name)
		}
	}
}

func TestThePageOfMoeIsServedWithItsOwnRulesAndNothingBesideIt(t *testing.T) {
	w := start(t)
	dir := filepath.Join(t.TempDir(), "web")
	for name, body := range map[string]string{"index.html": "<html>", "sw.js": "sw", "assets/a-1.wasm": "wasm", "assets/a-1.wasm.br": "small", "assets/app-1.json": `{ "id": "/", "start_url": "/", "scope": "/" }`, "../secret.txt": "of nobody", ".env": "of nobody"} {
		file := filepath.Join(dir, name)
		if err := errors.Join(os.MkdirAll(filepath.Dir(file), 0o755), os.WriteFile(file, []byte(body), 0o644)); err != nil {
			t.Fatal(err)
		}
	}
	w.s.Handler = w.s.door("moe.test", dir)
	b := w.browser()
	page := b.send("GET", "/app", nil)
	if page.Code != 200 || page.Body.String() != "<html>" || !strings.Contains(page.Header().Get("Content-Security-Policy"), "wasm-unsafe-eval") || page.Header().Get("Cache-Control") != "no-cache" || page.Header().Get("Cross-Origin-Embedder-Policy") != "require-corp" {
		t.Fatal(page.Code, page.Header())
	}
	small := b.send("GET", "/assets/a-1.wasm", nil, "Accept-Encoding", "gzip, br")
	if small.Body.String() != "small" || small.Header().Get("Content-Encoding") != "br" || small.Header().Get("Content-Type") != "application/wasm" || !strings.Contains(small.Header().Get("Cache-Control"), "immutable") {
		t.Fatal(small.Body, small.Header())
	}
	if whole := b.send("GET", "/assets/a-1.wasm", nil); whole.Body.String() != "wasm" || whole.Header().Get("Content-Encoding") != "" {
		t.Fatal(whole.Body, whole.Header())
	}
	for path, kept := range map[string]string{"/assets/app-1.json": "public, max-age=31536000, immutable", "/app.json": "no-cache"} {
		app := b.send("GET", path, nil)
		if app.Body.String() != `{ "id": "/app", "start_url": "/app", "scope": "/" }` || app.Result().Header.Get("Content-Type") != "application/json" || app.Result().Header.Get("Cache-Control") != kept {
			t.Fatal(path, app.Body, app.Header())
		}
	}
	if old := b.send("GET", "/web", nil); old.Code != 308 || old.Header().Get("Location") != "/app" {
		t.Fatal(old.Code, old.Header())
	}
	if home := b.send("GET", "/account", nil); !strings.Contains(home.Body.String(), `rel="manifest" href="/app.json"`) || !strings.Contains(home.Header().Get("Content-Security-Policy"), "manifest-src 'self'") {
		t.Fatal(home.Header())
	}
	for _, path := range []string{"/assets/../../secret.txt", "/assets/%2e%2e/%2e%2e/secret.txt", "/assets/../.env", "/assets/", "/assets", "/app/x", "/assets/none.js"} {
		if got := b.send("GET", path, nil); got.Code == 200 || strings.Contains(got.Body.String(), "of nobody") {
			t.Fatal(path, got.Code, got.Body)
		}
	}
}

// The field of the page takes any code this server has: one was cut at fourteen letters, and the owner could not come in.
func TestTheFieldOfTheCodeTakesTheLongestCode(t *testing.T) {
	js, err := page.ReadFile("page/app.js")
	if err != nil || !bytes.Contains(js, []byte(`class: "code", autocomplete: "one-time-code", autocapitalize: "characters", spellcheck: "false", maxlength: 40`)) {
		t.Fatal("the field of the code is shorter than 40 letters: ", err)
	}
	for _, c := range []struct {
		setup string
		good  bool
	}{{"", true}, {strings.Repeat("A", 40), true}, {strings.Repeat("A", 41), false}} {
		s, err := New(Config{Address: at, File: filepath.Join(t.TempDir(), "c.db"), Setup: c.setup})
		if (err == nil) != c.good {
			t.Fatal(len(c.setup), err)
		}
		if s != nil {
			s.db.Close()
		}
	}
}

// The pages are at another address, whose server asks this one for the rest and says for whom.
func TestThePagesMayBeSomewhereElse(t *testing.T) {
	const front, key = "https://pages.test", "0123456789abcdef0123456789abcdef"
	w := start(t)
	w.s.front, w.s.frontKey = front, key
	w.s.Handler = w.s.door("moe.test", "")
	w.s.from = func(r *http.Request) string { return "" }
	by := []string{"X-Moe-Front", key, "Origin", front}

	// Whoever opens this address goes to that one, with what they brought.
	if got := w.browser().send("GET", "/?app", nil); got.Code != 302 || got.Header().Get("Location") != front+"/account?app" {
		t.Fatal(got.Code, got.Header())
	}
	if got := w.browser().send("GET", "/.well-known/webauthn", nil); strings.TrimSpace(got.Body.String()) != `{"origins":["`+front+`"]}` {
		t.Fatal(got.Body)
	}
	// GitHub sends everybody here; who began there goes on there, where their cookie is.
	b := w.browser()
	went := b.send("GET", "/go/github", nil, by...)
	to, err := url.Parse(went.Header().Get("Location"))
	if err != nil || to.Query().Get("redirect_uri") != at+"/back/github" {
		t.Fatal(to, err)
	}
	back := "/back/github?code=c&state=" + url.QueryEscape(to.Query().Get("state"))
	if got := w.browser().send("GET", back, nil); got.Code != 302 || got.Header().Get("Location") != front+back {
		t.Fatal(got.Code, got.Header())
	}
	if got := b.send("GET", back, nil, by...); got.Code != 302 || !strings.HasPrefix(got.Header().Get("Location"), "/account") {
		t.Fatal(got.Code, got.Header())
	}
	// Another who says the same and does not know the key is nobody.
	r := httptest.NewRequest("GET", "/", nil)
	for said, is := range map[string]bool{key: true, "": false, key[1:]: false, strings.ToUpper(key): false} {
		if r.Header.Set("X-Moe-Front", said); w.s.fronted(r) != is {
			t.Error(said)
		}
	}
	for _, c := range []Config{{Address: at, Front: "pages.test", FrontKey: key}, {Address: at, Front: front, FrontKey: "short"}, {Address: at, Front: front + "/", FrontKey: key}} {
		c.File = filepath.Join(t.TempDir(), "c.db")
		if _, err := New(c); err == nil {
			t.Error("it started with ", c.Front, c.FrontKey)
		}
	}
}

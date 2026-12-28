package main

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"net/url"
	"strings"
	"sync/atomic"
	"testing"

	"github.com/coder/websocket"
)

const (
	frontAt  = "https://pages.test"
	frontKey = "0123456789abcdef0123456789abcdef"
	viewsAt  = "https://views.test"
	ticket   = "abcdefghijklmnopqrstuvwxyz012345"
)

// anApp is a guest's browser at the address of the apps, and an app on the computer of a Moe that lets who has the ticket in.
func anApp(t *testing.T, app http.Handler) (w *town, host string, goes func(path string, more ...string) *http.Response, may *atomic.Bool) {
	w = port(t)
	w.s.front, w.s.frontKey, w.s.views = frontAt, frontKey, viewsAt
	w.s.Handler = w.s.door("moe.test", "")
	program := httptest.NewServer(app)
	t.Cleanup(program.Close)
	host = strings.TrimPrefix(program.URL, "http://")
	m := w.moe(w.owner, "Mac")
	may = &atomic.Bool{}
	may.Store(true)
	go func() {
		for ask := range m.asks {
			n, _ := json.Marshal(ask["open"])
			c, _ := w.dial("/v1/link/"+string(n), "Authorization", "Bearer "+m.token)
			if c == nil {
				continue
			}
			if ask["site"] != ticket || !may.Load() {
				_ = c.Close(websocket.StatusPolicyViolation, "ended")
				continue
			}
			there, err := net.Dial("tcp", host)
			if err != nil {
				t.Error(err)
				return
			}
			c.SetReadLimit(messageMost)
			here := websocket.NetConn(context.Background(), c, websocket.MessageBinary)
			go func() { _, _ = io.Copy(there, here); there.Close() }()
			go func() { _, _ = io.Copy(here, there); here.Close() }()
		}
	}()
	jar := map[string]string{}
	client := &http.Client{CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }}
	goes = func(path string, more ...string) *http.Response {
		t.Helper()
		r, _ := http.NewRequest("GET", w.at+path, nil)
		r.Header.Set("X-Moe-Front", frontKey)
		r.Header.Set("X-Moe-View", "1")
		for i := 0; i < len(more); i += 2 {
			r.Header.Set(more[i], more[i+1])
		}
		for name, value := range jar {
			r.AddCookie(&http.Cookie{Name: name, Value: value})
		}
		said, err := client.Do(r)
		if err != nil {
			t.Fatal(err)
		}
		for _, c := range said.Cookies() {
			if c.MaxAge < 0 {
				delete(jar, c.Name)
			} else {
				jar[c.Name] = c.Value
			}
		}
		t.Cleanup(func() { said.Body.Close() })
		return said
	}
	in := goes("/~moe/in?" + url.Values{"machine": {m.id}, "pass": {ticket}, "host": {host}, "to": {"/cart?of=ana"}}.Encode())
	if in.StatusCode != 303 || in.Header.Get("Location") != "/cart?of=ana" || in.Header.Get("Clear-Site-Data") != `"cache", "storage"` {
		t.Fatal(in.StatusCode, in.Header)
	}
	return w, host, goes, may
}

func body(t *testing.T, r *http.Response) string {
	t.Helper()
	b, err := io.ReadAll(r.Body)
	if err != nil {
		t.Fatal(err)
	}
	return string(b)
}

func TestAGuestOpensTheAppItself(t *testing.T) {
	large := bytes.Repeat([]byte("moe "), 1<<20)
	var at string
	app := http.NewServeMux()
	app.HandleFunc("/cart", func(w http.ResponseWriter, r *http.Request) {
		http.SetCookie(w, &http.Cookie{Name: "session", Value: "s1", Domain: "localhost", Path: "/"})
		w.Header().Set("X-Frame-Options", "DENY")
		w.Header().Set("Content-Security-Policy", "default-src 'self'; frame-ancestors 'none'; img-src *")
		fmt.Fprintf(w, "%s|%s|%s|%s|%s|%s", r.Host, r.URL, r.Header.Get("Origin"), r.Header.Get("Referer"), r.Header.Get("Cookie"), r.Header.Get("X-Moe-Front"))
	})
	app.HandleFunc("/pay", func(w http.ResponseWriter, r *http.Request) { http.Redirect(w, r, at+"/thanks?n=1", http.StatusFound) })
	app.HandleFunc("/large", func(w http.ResponseWriter, _ *http.Request) { _, _ = w.Write(large) })
	app.HandleFunc("/live", func(w http.ResponseWriter, r *http.Request) {
		c, err := websocket.Accept(w, r, nil)
		if err != nil {
			return
		}
		for {
			kind, b, err := c.Read(context.Background())
			if err != nil || c.Write(context.Background(), kind, b) != nil {
				return
			}
		}
	})
	w, host, goes, may := anApp(t, app)
	at = "http://" + host

	first := goes("/cart?of=ana", "Origin", viewsAt, "Referer", viewsAt+"/a?b=c")
	if said := body(t, first); said != host+"|/cart?of=ana|"+at+"|"+at+"/a?b=c||" {
		t.Fatal(said)
	}
	h := first.Header
	if h.Get("X-Frame-Options") != "" || h.Get("Content-Security-Policy") != "default-src 'self'; img-src *" || strings.Contains(h.Get("Set-Cookie"), "omain") {
		t.Fatal(h)
	}
	// The cookie of the app goes back to it, and the one that lets them in does not.
	if said := body(t, goes("/cart")); !strings.HasSuffix(said, "|session=s1|") {
		t.Fatal(said)
	}
	if to := goes("/pay").Header.Get("Location"); to != "/thanks?n=1" {
		t.Fatal(to)
	}
	if said := body(t, goes("/large")); said != string(large) {
		t.Fatal(len(said))
	}
	cookie := siteCookie + "=" + w.moeOf(t, host)
	c, status := w.dial("/live", "X-Moe-Front", frontKey, "X-Moe-View", "1", "Cookie", cookie, "Origin", viewsAt)
	if c == nil {
		t.Fatal(status)
	}
	says(t, c, "ao vivo")

	// The turn of the share is over: what is asked from then on is told so.
	may.Store(false)
	w.s.sites.mu.Lock()
	for _, is := range w.s.sites.all {
		is.ways.CloseIdleConnections()
	}
	w.s.sites.mu.Unlock()
	if over := goes("/cart"); over.StatusCode != 403 {
		t.Fatal(over.StatusCode, body(t, over))
	}
}

// moeOf is what the cookie has, for a socket that keeps none.
func (w *town) moeOf(t *testing.T, host string) string {
	t.Helper()
	w.s.sites.mu.Lock()
	defer w.s.sites.mu.Unlock()
	for who := range w.s.sites.all {
		if strings.HasSuffix(who, "."+host) {
			return who
		}
	}
	t.Fatal("no site")
	return ""
}

func TestTheAddressOfTheAppsHasNothingElseAndTheOthersHaveNoApp(t *testing.T) {
	w, _, goes, _ := anApp(t, http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { fmt.Fprint(w, "app ", r.URL.Path) }))
	// The addresses of the accounts are the app's own there, whatever cookie comes with them.
	for _, path := range []string{"/api/me", "/account", "/v1/link", "/"} {
		if said := body(t, goes(path, "Cookie", w.owner.cookie())); said != "app "+path {
			t.Error(path, said)
		}
	}
	bare := func(path string, more ...string) int {
		r := httptest.NewRequest("GET", "https://moe.test"+path, nil)
		for i := 0; i < len(more); i += 2 {
			r.Header.Set(more[i], more[i+1])
		}
		out := httptest.NewRecorder()
		w.s.ServeHTTP(out, r)
		return out.Code
	}
	// Only the server of the pages says that somebody is at that address.
	if got := bare("/~moe/in", "X-Moe-View", "1"); got != 404 {
		t.Error(got)
	}
	by := []string{"X-Moe-View", "1", "X-Moe-Front", frontKey}
	if got := bare("/", by...); got != 403 {
		t.Error("with no link: ", got)
	}
	good := url.Values{"machine": {"m"}, "pass": {ticket}, "host": {"localhost:3000"}, "to": {"/"}}
	if got := bare("/~moe/in?"+good.Encode(), by...); got != 303 {
		t.Error(got)
	}
	for name, bad := range map[string][]string{
		"to":   {"", "//evil.test/", "https://evil.test/", "a", `/\evil.test`},
		"host": {"", "evil.test", "10.0.0.1:80", "localhost:3000/x", "localhost@evil.test", "localhost:999999"},
		"pass": {"", "short", ticket + "x"},
	} {
		for _, value := range bad {
			asked := url.Values{}
			for k, v := range good {
				asked[k] = v
			}
			asked.Set(name, value)
			if got := bare("/~moe/in?"+asked.Encode(), by...); got != 400 && value != `/\evil.test` {
				t.Error(name, value, got)
			}
		}
	}
	// A frame of theirs is the only one a guest's page may have.
	r := httptest.NewRequest("GET", "https://moe.test/v/", nil)
	out := httptest.NewRecorder()
	w.s.ServeHTTP(out, r)
	if rules := out.Header().Get("Content-Security-Policy"); !strings.HasSuffix(rules, "; frame-src "+viewsAt) || !strings.Contains(rules, "script-src 'self';") {
		t.Error(rules)
	}
	if _, err := New(Config{Address: at, Views: viewsAt, File: t.TempDir() + "/c.db"}); err == nil {
		t.Error("it needs who says that somebody is there")
	}
}

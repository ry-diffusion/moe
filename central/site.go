package main

import (
	"context"
	"errors"
	"net"
	"net/http"
	"net/http/httputil"
	"net/url"
	"regexp"
	"strings"
	"sync"
	"time"

	"github.com/coder/websocket"
)

// The app of a view, opened by each one in their own browser (card MOE-1390): a site of its own, at an address where there is nothing else, whose
// every request goes to one program of the computer that shares it. It has an address of its own because it is code of somebody else: at the one
// of the accounts it could act as whoever is signed in there. The Moe rules who may; here is only a cookie that says which Moe, and with what.

const (
	siteCookie = "__Host-moe-view"
	// Of one computer at once: a page asks for many files side by side.
	siteMost = 64
	// Each guest, and what their browser keeps open.
	siteEach = 12
	siteIdle = 5 * time.Minute
)

// What the cookie has: the machine, what lets the guest in, and what the program there is called.
var siteShape = regexp.MustCompile(`^([\w-]{1,64})\.([\w-]{32})\.((?:localhost|127\.0\.0\.1|\[::1\]|[a-z0-9-]+\.localhost)(?::\d{1,5})?)$`)

// sites has the way to each one that is looked at, for the next request of the same page.
type sites struct {
	mu  sync.Mutex
	all map[string]*site
}

type site struct {
	http.Handler
	ways *http.Transport
	used time.Time
}

// atSite serves the address of the apps.
func (s *Server) atSite(w http.ResponseWriter, r *http.Request) {
	if r.URL.Path == "/~moe/in" {
		s.comesIn(w, r)
		return
	}
	mine, err := r.Cookie(siteCookie)
	if err != nil || !siteShape.MatchString(mine.Value) {
		http.Error(w, "This page opens from the link that was shared with you.", http.StatusForbidden)
		return
	}
	s.site(mine.Value).ServeHTTP(w, r)
}

// comesIn is the first page of the frame: it says which app this browser sees here from now on. The one from before leaves nothing behind.
func (s *Server) comesIn(w http.ResponseWriter, r *http.Request) {
	asked := r.URL.Query()
	who := asked.Get("machine") + "." + asked.Get("pass") + "." + asked.Get("host")
	to, err := url.Parse(asked.Get("to"))
	if !siteShape.MatchString(who) || err != nil || to.Host != "" || to.Scheme != "" || !strings.HasPrefix(to.Path, "/") || strings.HasPrefix(to.Path, "//") {
		http.Error(w, "This link is not complete.", http.StatusBadRequest)
		return
	}
	h := w.Header()
	if had, err := r.Cookie(siteCookie); err != nil || had.Value != who {
		// Not "cookies": that is of the whole domain, and would sign the person out of everything.
		h.Set("Clear-Site-Data", `"cache", "storage"`)
		for _, c := range r.Cookies() {
			http.SetCookie(w, &http.Cookie{Name: c.Name, Path: "/", MaxAge: -1, Secure: true})
		}
	}
	http.SetCookie(w, &http.Cookie{Name: siteCookie, Value: who, Path: "/", Secure: true, HttpOnly: true, SameSite: http.SameSiteLaxMode, MaxAge: 24 * 60 * 60})
	h.Set("Cache-Control", "no-store")
	h.Set("Referrer-Policy", "no-referrer")
	http.Redirect(w, r, to.RequestURI(), http.StatusSeeOther)
}

func (s *Server) site(who string) http.Handler {
	s.sites.mu.Lock()
	defer s.sites.mu.Unlock()
	for key, other := range s.sites.all {
		if time.Since(other.used) > siteIdle && key != who {
			other.ways.CloseIdleConnections()
			delete(s.sites.all, key)
		}
	}
	is := s.sites.all[who]
	if is == nil {
		is = s.newSite(who)
		s.sites.all[who] = is
	}
	is.used = time.Now()
	return is
}

func (s *Server) newSite(who string) *site {
	of := siteShape.FindStringSubmatch(who)
	machine, ticket, host := of[1], of[2], of[3]
	ways := &http.Transport{
		DialContext:         func(ctx context.Context, _, _ string) (net.Conn, error) { return s.reach(ctx, machine, ticket) },
		MaxIdleConnsPerHost: siteEach,
		IdleConnTimeout:     90 * time.Second,
		// It goes on as it came.
		DisableCompression: true,
	}
	there := "http://" + host
	return &site{ways: ways, used: time.Now(), Handler: &httputil.ReverseProxy{
		Transport: ways,
		// What comes a little at a time is seen as it comes.
		FlushInterval: -1,
		Rewrite: func(r *httputil.ProxyRequest) {
			r.Out.URL.Scheme, r.Out.URL.Host, r.Out.Host = "http", host, host
			h := r.Out.Header
			for name := range h {
				if strings.HasPrefix(name, "X-Moe-") || strings.HasPrefix(name, "Cf-") || strings.HasPrefix(name, "X-Forwarded-") {
					h.Del(name)
				}
			}
			// To the program they are at its own address, or it would take them for another site.
			if h.Get("Origin") != "" {
				h.Set("Origin", there)
			}
			if from, err := url.Parse(h.Get("Referer")); err == nil && from.Host != "" {
				h.Set("Referer", there+from.RequestURI())
			}
			cookies := r.In.Cookies()
			h.Del("Cookie")
			for _, c := range cookies {
				if c.Name != siteCookie {
					r.Out.AddCookie(c)
				}
			}
		},
		ModifyResponse: func(r *http.Response) error {
			h := r.Header
			if to, ok := strings.CutPrefix(h.Get("Location"), there); ok {
				h.Set("Location", "/"+strings.TrimPrefix(to, "/"))
			}
			// It is in a frame of ours, and a cookie of it is of no other address.
			h.Del("X-Frame-Options")
			h.Del("Strict-Transport-Security")
			h.Del("Clear-Site-Data")
			if rules := h.Values("Content-Security-Policy"); len(rules) > 0 {
				h.Del("Content-Security-Policy")
				for _, rule := range rules {
					h.Add("Content-Security-Policy", withoutAncestors(rule))
				}
			}
			if h.Get("Access-Control-Allow-Origin") == there {
				h.Set("Access-Control-Allow-Origin", s.views)
			}
			given := r.Cookies()
			h.Del("Set-Cookie")
			for _, c := range given {
				if c.Name != siteCookie {
					c.Domain = ""
					h.Add("Set-Cookie", c.String())
				}
			}
			return nil
		},
		ErrorHandler: func(w http.ResponseWriter, _ *http.Request, err error) {
			status, says := http.StatusBadGateway, "The app did not answer. It may be stopped."
			var why websocket.CloseError
			if errors.As(err, &why) && why.Reason == "ended" {
				status, says = http.StatusForbidden, "This invite is over."
			}
			http.Error(w, says, status)
		},
	}}
}

func withoutAncestors(rule string) string {
	var kept []string
	for part := range strings.SplitSeq(rule, ";") {
		if name := strings.ToLower(strings.TrimSpace(part)); name != "" && !strings.HasPrefix(name, "frame-ancestors") {
			kept = append(kept, strings.TrimSpace(part))
		}
	}
	return strings.Join(kept, "; ")
}

// reach is one connection to the program: the Moe dials back for it as for a guest, and asks itself whether they may.
func (s *Server) reach(ctx context.Context, machine, ticket string) (net.Conn, error) {
	p := &pass{machine: machine, site: true}
	if err := s.db.QueryRowContext(ctx, "SELECT account FROM machines WHERE id = ?", machine).Scan(&p.account); err != nil {
		return nil, err
	}
	c, err := s.call(ctx, p, map[string]any{"guest": true, "site": ticket}, func() error { return nil })
	if err != nil {
		return nil, err
	}
	conn := &through{Conn: websocket.NetConn(c.ctx, c.there, websocket.MessageBinary), done: c.close}
	return conn, nil
}

// through is closed with what it came by.
type through struct {
	net.Conn
	done func()
	once sync.Once
}

func (t *through) Close() error {
	err := t.Conn.Close()
	t.once.Do(t.done)
	return err
}

// whereSites are is asked by the page of a guest, which shows one in a frame.
func (s *Server) whereSites(w http.ResponseWriter, _ *http.Request) error {
	return say(w, http.StatusOK, map[string]string{"at": s.views})
}

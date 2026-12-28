package main

import (
	"context"
	"encoding/base64"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"github.com/coder/websocket"
)

// town is the server on a port of this computer, with the owner in it.
type town struct {
	*world
	at    string
	owner *browser
}

func port(t *testing.T) *town {
	w := start(t)
	web := httptest.NewServer(http.HandlerFunc(func(rw http.ResponseWriter, r *http.Request) {
		r.Host = "moe.test"
		w.s.ServeHTTP(rw, r)
	}))
	t.Cleanup(web.Close)
	return &town{w, web.URL, w.owner()}
}

func (w *town) dial(path string, headers ...string) (*websocket.Conn, int) {
	w.Helper()
	h := http.Header{}
	for i := 0; i < len(headers); i += 2 {
		h.Set(headers[i], headers[i+1])
	}
	ctx, cancel := context.WithTimeout(context.Background(), 12*time.Second)
	defer cancel()
	c, said, err := websocket.Dial(ctx, w.at+path, &websocket.DialOptions{HTTPHeader: h})
	if err != nil {
		if said == nil {
			return nil, 0
		}
		return nil, said.StatusCode
	}
	w.Cleanup(func() { c.CloseNow() })
	return c, 101
}

func (b *browser) cookie() string { return "__Host-moe=" + b.cookies["__Host-moe"] }

// moe is a Moe on its line, that answers each call by saying back what it hears.
type moe struct {
	id, token string
	line      *websocket.Conn
	asks      chan map[string]any
	lists     chan []any
	whose     chan map[string]any
	ended     chan websocket.CloseError
}

// asks is a Moe that wants to come in: its socket, and the code its person opens.
func (w *town) asks(name, kind string) (*websocket.Conn, string) {
	w.Helper()
	c, _ := w.dial("/v1/ask")
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	b, _ := json.Marshal(map[string]string{"name": name, "kind": kind})
	if err := c.Write(ctx, websocket.MessageText, b); err != nil {
		w.Fatal(err)
	}
	said := heard(w.T, c)
	_, code, _ := strings.Cut(said["open"], at+"/#machine=")
	return c, code
}

func heard(t *testing.T, c *websocket.Conn) map[string]string {
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	_, b, err := c.Read(ctx)
	var said map[string]string
	if err == nil {
		err = json.Unmarshal(b, &said)
	}
	if err != nil {
		said = map[string]string{"ended": err.Error()}
	}
	return said
}

func (w *town) adds(owner *browser, name string) (id, token string) {
	w.Helper()
	c, code := w.asks(name, "mac")
	if seen := owner.ask(200, "GET", "/api/machines/asked/"+code, nil); seen["name"] != name || seen["kind"] != "mac" {
		w.Fatal(seen)
	}
	owner.ask(200, "POST", "/api/machines/asked/"+code, nil)
	took := heard(w.T, c)
	if took["id"] == "" || took["token"] == "" {
		w.Fatal(took)
	}
	return took["id"], took["token"]
}

func (w *town) moe(owner *browser, name string) *moe {
	w.Helper()
	id, token := w.adds(owner, name)
	m := &moe{id: id, token: token, asks: make(chan map[string]any, 8), lists: make(chan []any, 8), whose: make(chan map[string]any, 8), ended: make(chan websocket.CloseError, 1)}
	m.line, _ = w.dial("/v1/link", "Authorization", "Bearer "+token)
	if m.line == nil {
		w.Fatal("no line")
	}
	go func() {
		for {
			_, b, err := m.line.Read(context.Background())
			if err != nil {
				is, _ := err.(websocket.CloseError)
				if s := websocket.CloseStatus(err); s != -1 {
					is.Code = s
					is.Reason = err.Error()
				}
				m.ended <- is
				return
			}
			var said map[string]any
			_ = json.Unmarshal(b, &said)
			if list, there := said["machines"].([]any); there {
				m.lists <- list
			} else if who, there := said["account"].(map[string]any); there {
				m.whose <- who
			} else {
				m.asks <- said
			}
		}
	}()
	return m
}

func (m *moe) echoes(w *town) {
	go func() {
		for ask := range m.asks {
			n, _ := json.Marshal(ask["open"])
			c, _ := w.dial("/v1/link/"+string(n), "Authorization", "Bearer "+m.token)
			if c == nil {
				continue
			}
			c.SetReadLimit(messageMost)
			go func() {
				for {
					kind, b, err := c.Read(context.Background())
					if err != nil || c.Write(context.Background(), kind, b) != nil {
						return
					}
				}
			}()
		}
	}()
}

func says(t *testing.T, c *websocket.Conn, what string) {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if err := c.Write(ctx, websocket.MessageBinary, []byte(what)); err != nil {
		t.Fatal(err)
	}
	c.SetReadLimit(messageMost)
	if kind, b, err := c.Read(ctx); err != nil || kind != websocket.MessageBinary || string(b) != what {
		t.Fatalf("%v %d bytes: %v", kind, len(b), err)
	}
}

func ends(t *testing.T, c *websocket.Conn, why string) {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
	defer cancel()
	if _, _, err := c.Read(ctx); err == nil || !strings.Contains(err.Error(), why) {
		t.Fatalf("it ended with %v, not %q", err, why)
	}
}

func TestADeviceOpensAMachineOfItsAccountThroughHere(t *testing.T) {
	w := port(t)
	m := w.moe(w.owner, "MacBook")
	m.echoes(w)
	c, status := w.dial("/v1/to/"+m.id, "Cookie", w.owner.cookie(), "Origin", at)
	if c == nil {
		t.Fatal(status)
	}
	says(t, c, "hello")
	says(t, c, strings.Repeat("x", 1<<20))
	list := w.owner.ask(200, "GET", "/api/me", nil)["machines"].([]any)
	if is := list[0].(map[string]any); len(list) != 1 || is["on"] != true || is["label"] != "MacBook" || is["kind"] != "mac" {
		t.Fatal(list)
	}
	// Two at once, and one that leaves does not end the other.
	d, _ := w.dial("/v1/to/"+m.id, "Cookie", w.owner.cookie(), "Origin", at)
	says(t, d, "me too")
	d.Close(websocket.StatusNormalClosure, "")
	says(t, c, "still here")
}

func TestTheMoeIsToldWhoAsks(t *testing.T) {
	w := port(t)
	m := w.moe(w.owner, "MacBook")
	go w.dial("/v1/to/"+m.id, "Cookie", w.owner.cookie(), "Origin", at)
	ask := <-m.asks
	if ask["name"] != "Mac, Safari" || ask["scope"] != "control" || ask["device"] == "" {
		t.Fatal(ask)
	}
	// Another machine of the same person cannot answer for it, and neither can one that nobody called.
	other := w.moe(w.owner, "Other")
	n, _ := json.Marshal(ask["open"])
	if _, status := w.dial("/v1/link/"+string(n), "Authorization", "Bearer "+other.token); status != 404 {
		t.Fatal(status)
	}
	if _, status := w.dial("/v1/link/999", "Authorization", "Bearer "+m.token); status != 404 {
		t.Fatal(status)
	}
	if c, _ := w.dial("/v1/link/"+string(n), "Authorization", "Bearer "+m.token); c == nil {
		t.Fatal("the one that was asked for could not answer")
	}
	if _, status := w.dial("/v1/link/"+string(n), "Authorization", "Bearer "+m.token); status != 404 {
		t.Fatal("a call was answered twice: ", status)
	}
}

func TestNobodyElseOpensAMachine(t *testing.T) {
	w := port(t)
	m := w.moe(w.owner, "MacBook")
	m.echoes(w)
	b := w.browser()
	b.ask(200, "POST", "/api/join", map[string]any{"code": w.owner.ask(201, "POST", "/api/accounts", map[string]string{"name": "Demo"})["code"]})
	theirs := w.moe(b, "Theirs")
	for name, is := range map[string]struct {
		status  int
		headers []string
	}{
		"nobody":                       {401, []string{"Origin", at}},
		"another account":              {404, []string{"Origin", at, "Cookie", b.cookie()}},
		"a machine of another account": {404, []string{"Authorization", "Bearer " + theirs.token}},
		"a token that is not one":      {401, []string{"Authorization", "Bearer x"}},
		// The browser is the owner's, and the page is not.
		"a page of somebody else's": {403, []string{"Origin", "https://evil.example", "Cookie", w.owner.cookie()}},
	} {
		if _, status := w.dial("/v1/to/"+m.id, is.headers...); status != is.status {
			t.Errorf("%s: %d, not %d", name, status, is.status)
		}
	}
	b.refused(404, "gone", "DELETE", "/api/machines/"+m.id, nil)
	if _, status := w.dial("/v1/link", "Cookie", w.owner.cookie()); status != 401 {
		t.Error("a browser made itself a machine: ", status)
	}
	// The owner of the server is not the owner of what is not theirs.
	if _, status := w.dial("/v1/to/"+theirs.id, "Origin", at, "Cookie", w.owner.cookie()); status != 404 {
		t.Error("the owner of the server opened somebody's machine: ", status)
	}
}

// Card MOE-1415: one name for a computer, wherever it is written, and what it calls itself beside it.
func TestAComputerHasTheNameItsPersonGives(t *testing.T) {
	w := port(t)
	m := w.moe(w.owner, "moe-dev")
	other := w.moe(w.owner, "MacBook")
	is := func() (string, string) {
		for _, p := range w.owner.ask(200, "GET", "/api/me", nil)["machines"].([]any) {
			if p := p.(map[string]any); p["id"] == m.id {
				return p["label"].(string), p["host"].(string)
			}
		}
		t.Fatal("it is gone")
		return "", ""
	}
	if name, host := is(); name != "moe-dev" || host != "moe-dev" {
		t.Fatal(name, host)
	}
	w.owner.ask(200, "PATCH", "/api/machines/"+m.id, map[string]any{"name": "  Oficina   São Paulo "})
	if name, host := is(); name != "Oficina São Paulo" || host != "moe-dev" {
		t.Fatal(name, host)
	}
	w.owner.refused(400, "name", "PATCH", "/api/machines/"+m.id, map[string]any{"name": " "})
	stranger := w.browser()
	stranger.ask(200, "POST", "/api/join", map[string]any{"code": w.owner.ask(201, "POST", "/api/accounts", map[string]string{"name": "Demo"})["code"]})
	stranger.refused(404, "gone", "PATCH", "/api/machines/"+m.id, map[string]any{"name": "mine"})

	// A Moe of the account says it too, and one of another account does not.
	gives := func(token, name string) websocket.StatusCode {
		c, status := w.dial("/v1/name/"+m.id, "Authorization", "Bearer "+token)
		if c == nil {
			return websocket.StatusCode(status)
		}
		b, _ := json.Marshal(map[string]string{"name": name})
		_ = c.Write(t.Context(), websocket.MessageText, b)
		_, _, err := c.Read(t.Context())
		if err == nil {
			_, _, err = c.Read(t.Context())
		}
		return websocket.CloseStatus(err)
	}
	theirs := w.moe(stranger, "PC")
	if is := gives(other.token, "Oficina SP"); is != websocket.StatusNormalClosure {
		t.Fatal(is)
	}
	for _, no := range []websocket.StatusCode{gives(theirs.token, "x"), gives(other.token, " ")} {
		if no != websocket.StatusPolicyViolation {
			t.Fatal(no)
		}
	}
	if is := gives("x", "x"); is != 401 {
		t.Fatal(is)
	}
	if name, host := is(); name != "Oficina SP" || host != "moe-dev" {
		t.Fatal(name, host)
	}
}

func TestWhatIsTakenOffEndsAtOnce(t *testing.T) {
	w := port(t)
	m := w.moe(w.owner, "MacBook")
	m.echoes(w)
	phone := w.browser()
	phone.goes("github", hub(1, "owner"))
	open := func(b *browser) *websocket.Conn {
		c, status := w.dial("/v1/to/"+m.id, "Cookie", b.cookie(), "Origin", at)
		if c == nil {
			t.Fatal(status)
		}
		says(t, c, "hi")
		return c
	}
	a, b := open(w.owner), open(phone)
	var other string
	for _, d := range w.owner.ask(200, "GET", "/api/me", nil)["devices"].([]any) {
		if d := d.(map[string]any); d["here"] != true {
			other = d["id"].(string)
		}
	}
	w.owner.ask(200, "DELETE", "/api/devices/"+other, nil)
	ends(t, b, "revoked")
	says(t, a, "I am still in")
	w.owner.ask(200, "DELETE", "/api/machines/"+m.id, nil)
	ends(t, a, "revoked")
	select {
	case is := <-m.ended:
		if !strings.Contains(is.Reason, "revoked") {
			t.Fatal(is)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("the line of a machine that was taken off goes on")
	}
	if _, status := w.dial("/v1/link", "Authorization", "Bearer "+m.token); status != 401 {
		t.Fatal(status)
	}
}

func TestALineThatFallsEndsWhatCameThroughAndComesBack(t *testing.T) {
	w := port(t)
	m := w.moe(w.owner, "MacBook")
	m.echoes(w)
	c, _ := w.dial("/v1/to/"+m.id, "Cookie", w.owner.cookie(), "Origin", at)
	says(t, c, "hi")
	m.line.CloseNow()
	if _, _, err := c.Read(context.Background()); err == nil {
		t.Fatal("it goes on without the line")
	}
	for range 50 {
		if !w.s.mesh.on(m.id) {
			break
		}
		time.Sleep(20 * time.Millisecond)
	}
	if _, status := w.dial("/v1/to/"+m.id, "Cookie", w.owner.cookie(), "Origin", at); status != 503 {
		t.Fatal(status)
	}
	if again, status := w.dial("/v1/link", "Authorization", "Bearer "+m.token); again == nil {
		t.Fatal(status)
	}
	if !w.s.mesh.on(m.id) {
		t.Fatal("it is back, and is not said to be")
	}
}

// The first line of a computer that slept is still there when it dials again.
func TestANewLineTakesThePlaceOfTheOldOne(t *testing.T) {
	w := port(t)
	m := w.moe(w.owner, "MacBook")
	if again, status := w.dial("/v1/link", "Authorization", "Bearer "+m.token); again == nil {
		t.Fatal(status)
	}
	select {
	case is := <-m.ended:
		if strings.Contains(is.Reason, "revoked") {
			t.Fatal("it was told that it was taken off: ", is)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("two lines of one machine")
	}
	if !w.s.mesh.on(m.id) {
		t.Fatal("the end of the old one took the new one off")
	}
}

func TestTheMachinesOfAnAccountHearOfEachOther(t *testing.T) {
	w := port(t)
	one := w.moe(w.owner, "One")
	if list := <-one.lists; len(list) != 1 {
		t.Fatal(list)
	}
	two := w.moe(w.owner, "Two")
	two.echoes(w)
	for {
		select {
		case list := <-one.lists:
			if len(list) != 2 || list[1].(map[string]any)["on"] != true || list[0].(map[string]any)["here"] != true || list[1].(map[string]any)["here"] != nil {
				continue
			}
		case <-time.After(3 * time.Second):
			t.Fatal("one did not hear that two came")
		}
		break
	}
	c, status := w.dial("/v1/to/"+two.id, "Authorization", "Bearer "+one.token)
	if c == nil {
		t.Fatal(status)
	}
	says(t, c, "from one to two")
	// A page that is on one asks for the next under it.
	d, status := w.dial("/v1/to/"+one.id+"/to/"+two.id, "Cookie", w.owner.cookie(), "Origin", at)
	if d == nil {
		t.Fatal(status)
	}
	says(t, d, "by way of one")
}

func TestAMachineIsAddedByWhoIsInWhileItAsks(t *testing.T) {
	w := port(t)
	if c, code := w.asks("x", "toaster"); code != "" || c == nil {
		t.Fatal("a toaster came in")
	}
	c, code := w.asks("Mac", "mac")
	w.browser().refused(401, "out", "GET", "/api/machines/asked/"+code, nil)
	w.browser().refused(401, "out", "POST", "/api/machines/asked/"+code, nil)
	w.owner.ask(200, "POST", "/api/machines/asked/"+code, nil)
	if took := heard(t, c); took["token"] == "" {
		t.Fatal(took)
	}
	left, code := w.asks("Gone", "mac")
	left.CloseNow()
	for range 100 {
		w.s.mesh.mu.Lock()
		n := len(w.s.mesh.asks)
		w.s.mesh.mu.Unlock()
		if n == 0 {
			break
		}
		time.Sleep(20 * time.Millisecond)
	}
	w.owner.refused(400, "late", "GET", "/api/machines/asked/"+code, nil)
	w.owner.refused(400, "late", "POST", "/api/machines/asked/"+code, nil)
	if list := w.owner.ask(200, "GET", "/api/me", nil)["machines"].([]any); len(list) != 1 {
		t.Fatal(list)
	}
}

func TestAMachineKnowsWhoseItIs(t *testing.T) {
	w := port(t)
	m := w.moe(w.owner, "MacBook")
	if who := <-m.whose; who["name"] != "owner" {
		t.Fatal(who)
	}
	w.owner.ask(200, "PATCH", "/api/me", map[string]string{"name": "Ana Clara"})
	if who := <-m.whose; who["name"] != "Ana Clara" {
		t.Fatal(who)
	}
	w.owner.send("PUT", "/api/me/photo", png)
	if who := <-m.whose; who["photo"] != base64.StdEncoding.EncodeToString(png) {
		t.Fatal(who)
	}
	w.owner.ask(200, "DELETE", "/api/me/photo", nil)
	if who := <-m.whose; who["photo"] != nil {
		t.Fatal(who)
	}
}

// A guest is in no account: with the link they get to the machine, which rules them, and to nothing else of this server.
func TestAGuestReachesTheMachineOfTheirLinkAndNothingElse(t *testing.T) {
	w := port(t)
	m := w.moe(w.owner, "MacBook")
	go func() {
		// It is told that it is a guest, and of no device and no scope.
		if ask := <-m.asks; ask["guest"] != true || ask["scope"] != nil || ask["device"] != nil {
			t.Error(ask)
		} else {
			m.asks <- ask
			m.echoes(w)
		}
	}()
	c, status := w.dial("/v1/view/"+m.id, "Origin", at)
	if c == nil {
		t.Fatal(status)
	}
	says(t, c, "the key")
	if _, status := w.dial("/v1/view/"+m.id, "Origin", "https://evil.example"); status != 403 {
		t.Error("a page of somebody else's: ", status)
	}
	for _, path := range []string{"/api/machines/asked/x", "/photo/x"} {
		w.browser().refused(401, "out", "GET", path, nil)
	}
	gone, _ := w.dial("/v1/view/nobody", "Origin", at)
	ends(t, gone, "ended")
	// The guests of a machine are few, and take no room from its person.
	all := []*websocket.Conn{c}
	for len(all) < guestsMost {
		g, _ := w.dial("/v1/view/"+m.id, "Origin", at)
		says(t, g, "me too")
		all = append(all, g)
	}
	more, _ := w.dial("/v1/view/"+m.id, "Origin", at)
	ends(t, more, "away")
	mine, status := w.dial("/v1/to/"+m.id, "Cookie", w.owner.cookie(), "Origin", at)
	if mine == nil {
		t.Fatal(status)
	}
	says(t, mine, "my own machine")
	w.owner.ask(200, "DELETE", "/api/machines/"+m.id, nil)
	ends(t, all[0], "revoked")
}

// A Moe answers with megabytes, and nobody asks it for as many.
func TestAnAnswerMayBeMuchLargerThanWhatIsAsked(t *testing.T) {
	w := port(t)
	m := w.moe(w.owner, "MacBook")
	board := strings.Repeat("card", 2<<20)
	go func() {
		ask := <-m.asks
		n, _ := json.Marshal(ask["open"])
		c, _ := w.dial("/v1/link/"+string(n), "Authorization", "Bearer "+m.token)
		if _, _, err := c.Read(context.Background()); err == nil {
			_ = c.Write(context.Background(), websocket.MessageBinary, []byte(board))
		}
		_, _, _ = c.Read(context.Background())
	}()
	c, status := w.dial("/v1/to/"+m.id, "Cookie", w.owner.cookie(), "Origin", at)
	if c == nil {
		t.Fatal(status)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	c.SetReadLimit(-1)
	if err := c.Write(ctx, websocket.MessageBinary, []byte("the board")); err != nil {
		t.Fatal(err)
	}
	if _, b, err := c.Read(ctx); err != nil || string(b) != board {
		t.Fatal(len(b), err)
	}
	if err := c.Write(ctx, websocket.MessageBinary, make([]byte, messageMost+1)); err == nil {
		if _, _, err = c.Read(ctx); err == nil {
			t.Fatal("a device sends as much as it wants")
		}
	}
}

package main

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"log"
	"net/http"
	"slices"
	"strings"
	"sync"
	"time"

	"github.com/coder/websocket"
)

// The machines of an account, as a hub of ADR 0192 has them, with nothing between but HTTPS: each Moe dials here and keeps a line. When a device
// asks for it, the line says so, the Moe dials once more, and from there this server passes messages and reads none of them. Each Moe goes on
// ruling itself: it is told who asks, and decides.

const (
	beat        = 15 * time.Second
	answerIn    = 10 * time.Second
	messageMost = 1<<20 + 1
	// Of what a Moe says to a device: the board of somebody with many cards comes whole, in megabytes.
	answerMost = 32 << 20
	openMost   = 32
	guestsMost = 16
)

type machine struct {
	id, account, name string
}

// line is a Moe that is on.
type line struct {
	say  chan any
	stop context.CancelCauseFunc
}

// call is a device that waits for a Moe to dial back.
type call struct {
	machine string
	back    chan *websocket.Conn
}

// pass is a device on a Moe, or a guest: someone who is in no account and has a link of a view of it.
type pass struct {
	session, account, machine string
	guest                     bool
	// One connection of a guest's browser to the app of a view (`site.go`).
	site bool
	stop context.CancelCauseFunc
}

type mesh struct {
	mu     sync.Mutex
	last   uint64
	lines  map[string]*line
	calls  map[uint64]call
	passes map[*pass]bool
	asks   map[string]*newcomer
}

func newMesh() *mesh {
	return &mesh{lines: map[string]*line{}, calls: map[uint64]call{}, passes: map[*pass]bool{}, asks: map[string]*newcomer{}}
}

var (
	errRevoked = errors.New("revoked")
	errReplace = errors.New("another line of the same machine")
)

// cut ends what is open and no longer may be. The person took it off: it is not a line that fell.
func (m *mesh) cut(which func(pass) bool, machines ...string) {
	m.mu.Lock()
	defer m.mu.Unlock()
	for p := range m.passes {
		if which(*p) {
			p.stop(errRevoked)
		}
	}
	for _, id := range machines {
		if l := m.lines[id]; l != nil {
			l.stop(errRevoked)
		}
	}
}

func (m *mesh) on(id string) bool {
	m.mu.Lock()
	defer m.mu.Unlock()
	return m.lines[id] != nil
}

// ---- a machine comes to the account ----

var kinds = map[string]bool{"mac": true, "windows": true, "linux": true, "server": true}

// newcomer is a Moe that is in no account and asks to be. It stays on its socket until its person says yes here, so there is nothing to keep.
type newcomer struct {
	Name string `json:"name"`
	Kind string `json:"kind"`
	yes  chan string
}

func (s *Server) ask(w http.ResponseWriter, r *http.Request) error {
	c, err := s.accept(w, r)
	if err != nil {
		return nil
	}
	defer c.CloseNow()
	hello, cancel := context.WithTimeout(r.Context(), answerIn)
	defer cancel()
	c.SetReadLimit(4 << 10)
	_, b, err := c.Read(hello)
	is := newcomer{yes: make(chan string, 1)}
	if err != nil || json.Unmarshal(b, &is) != nil {
		return nil
	}
	if is.Name = clean(is.Name); is.Name == "" || !kinds[is.Kind] {
		c.Close(websocket.StatusPolicyViolation, "a name and a kind of computer")
		return nil
	}
	code := newCode()
	s.mesh.mu.Lock()
	// It is asked by nobody that is known, so there is an end to how many.
	many := len(s.mesh.asks) >= 1000
	if !many {
		s.mesh.asks[code] = &is
	}
	s.mesh.mu.Unlock()
	if many {
		c.Close(websocket.StatusTryAgainLater, "too many ask now")
		return nil
	}
	defer func() {
		s.mesh.mu.Lock()
		delete(s.mesh.asks, code)
		s.mesh.mu.Unlock()
	}()
	b, _ = json.Marshal(map[string]string{"open": s.address + "/#machine=" + code})
	if write(c, b) != nil {
		return nil
	}
	// It says nothing more: this ends when it leaves.
	gone := c.CloseRead(context.Background())
	late := time.After(wait)
	for beats := time.NewTicker(beat); ; {
		select {
		case account := <-is.yes:
			beats.Stop()
			id, token := random(9), random(32)
			if _, err := s.run("INSERT INTO machines (id, account, name, kind, hash, made, seen) VALUES (?, ?, ?, ?, ?, ?, ?)", id, account, is.Name, is.Kind, hash(token), s.ms(), s.ms()); err != nil {
				log.Print("a machine was not kept: ", err)
				return nil
			}
			b, _ := json.Marshal(map[string]string{"id": id, "token": token})
			if write(c, b) != nil {
				_, _ = s.run("DELETE FROM machines WHERE id = ?", id)
				return nil
			}
			c.Close(websocket.StatusNormalClosure, "")
			return nil
		case <-beats.C:
			alive, cancel := context.WithTimeout(context.Background(), beat)
			err := c.Ping(alive)
			cancel()
			if err != nil {
				return nil
			}
		case <-gone.Done():
			return nil
		case <-late:
			c.Close(websocket.StatusPolicyViolation, "late")
			return nil
		}
	}
}

func (s *Server) asked(r *http.Request) (*newcomer, error) {
	s.mesh.mu.Lock()
	defer s.mesh.mu.Unlock()
	if is := s.mesh.asks[letters(r.PathValue("code"))]; is != nil {
		return is, nil
	}
	return nil, errLate
}

// whichMachine is what the person reads before they say yes.
func (s *Server) whichMachine(w http.ResponseWriter, r *http.Request, _ session) error {
	is, err := s.asked(r)
	if err != nil {
		return err
	}
	return say(w, http.StatusOK, is)
}

func (s *Server) addMachine(w http.ResponseWriter, r *http.Request, mine session) error {
	is, err := s.asked(r)
	if err != nil {
		return err
	}
	select {
	case is.yes <- mine.account:
		return done(w)
	default:
		return errLate
	}
}

func (s *Server) dropMachine(w http.ResponseWriter, r *http.Request, mine session) error {
	id := r.PathValue("id")
	if there, err := s.run("DELETE FROM machines WHERE id = ? AND account = ?", id, mine.account); err != nil || !there {
		return or(err, no{http.StatusNotFound, "gone"})
	}
	s.mesh.cut(func(p pass) bool { return p.machine == id || p.session == id }, id)
	s.tell(mine.account)
	return done(w)
}

// nameMachine gives a machine of the account a name, which each of its Moes is told and shows from then on. What it calls itself is kept beside it:
// that is what another machine knows it by.
func (s *Server) nameMachine(account, id, name string) error {
	there, err := s.run("UPDATE machines SET host = CASE host WHEN '' THEN name ELSE host END, name = ? WHERE id = ? AND account = ?", name, id, account)
	if err != nil || !there {
		return or(err, no{http.StatusNotFound, "gone"})
	}
	s.tell(account)
	return nil
}

// name: a Moe says the name its person gave to a machine of their account, itself too.
func (s *Server) name(w http.ResponseWriter, r *http.Request) error {
	mine, err := s.machine(r)
	if err != nil {
		return err
	}
	c, err := s.accept(w, r)
	if err != nil {
		return nil
	}
	defer c.CloseNow()
	hello, cancel := context.WithTimeout(r.Context(), answerIn)
	defer cancel()
	c.SetReadLimit(4 << 10)
	var is struct {
		Name string `json:"name"`
	}
	if _, b, err := c.Read(hello); err != nil || json.Unmarshal(b, &is) != nil {
		return nil
	}
	if is.Name = clean(is.Name); is.Name == "" {
		c.Close(websocket.StatusPolicyViolation, "a name")
		return nil
	}
	if err := s.nameMachine(mine.account, r.PathValue("id"), is.Name); err != nil {
		c.Close(websocket.StatusPolicyViolation, "gone")
		return nil
	}
	if write(c, []byte("{}")) == nil {
		c.Close(websocket.StatusNormalClosure, "")
	}
	return nil
}

// machine is the Moe that asks, by its token.
func (s *Server) machine(r *http.Request) (machine, error) {
	var is machine
	token, there := strings.CutPrefix(r.Header.Get("Authorization"), "Bearer ")
	if !there {
		return is, errOut
	}
	err := s.db.QueryRow("SELECT id, account, name FROM machines WHERE hash = ?", hash(token)).Scan(&is.id, &is.account, &is.name)
	if errors.Is(err, sql.ErrNoRows) {
		err = errOut
	}
	return is, err
}

type peer struct {
	ID    string `json:"id"`
	Label string `json:"label"`
	// Host is what it calls itself, whatever its name is here.
	Host string `json:"host"`
	Kind string `json:"kind"`
	On   bool   `json:"on"`
	// Here is said to a machine of itself.
	Here bool  `json:"here,omitempty"`
	At   int64 `json:"at"`
}

func (s *Server) machines(account string) ([]peer, error) {
	list, err := all(s, "SELECT id, name, CASE host WHEN '' THEN name ELSE host END, kind, seen FROM machines WHERE account = ? ORDER BY name, made", func(r *sql.Rows, p *peer) error { return r.Scan(&p.ID, &p.Label, &p.Host, &p.Kind, &p.At) }, account)
	for i := range list {
		list[i].On = s.mesh.on(list[i].ID)
	}
	return list, err
}

// tell says to each machine of the account that is on who the others are.
func (s *Server) tell(account string) {
	list, err := s.machines(account)
	if err != nil {
		return
	}
	s.mesh.mu.Lock()
	defer s.mesh.mu.Unlock()
	for i, p := range list {
		if l := s.mesh.lines[p.ID]; l != nil {
			its := slices.Clone(list)
			its[i].Here = true
			l.tell(map[string]any{"machines": its})
		}
	}
}

// tellWho says to the machines of the account that are on whose they are, which is what each shows in its window: the name, and the photo as it is.
func (s *Server) tellWho(account string) {
	var name string
	var photo []byte
	if s.db.QueryRow("SELECT name, photo FROM accounts WHERE id = ?", account).Scan(&name, &photo) != nil {
		return
	}
	list, err := s.machines(account)
	if err != nil {
		return
	}
	s.mesh.mu.Lock()
	defer s.mesh.mu.Unlock()
	for _, p := range list {
		if l := s.mesh.lines[p.ID]; l != nil {
			l.tell(map[string]any{"account": map[string]any{"name": name, "photo": photo}})
		}
	}
}

// tell never waits: a line that does not read is one that fell.
func (l *line) tell(what any) bool {
	select {
	case l.say <- what:
		return true
	default:
		l.stop(errors.New("it does not read"))
		return false
	}
}

// ---- the lines ----

func (s *Server) accept(w http.ResponseWriter, r *http.Request) (*websocket.Conn, error) {
	// A browser says where the page is, and only a page of this server may open one: a socket is a GET, which the guard of the forms lets by.
	var pages websocket.AcceptOptions
	if s.front != "" {
		pages.OriginPatterns = []string{s.front}
	}
	c, err := websocket.Accept(w, r, &pages)
	if err == nil {
		c.SetReadLimit(messageMost)
	}
	return c, err
}

// end says why to the other side, in the words a Moe knows (`links.rs`).
func end(c *websocket.Conn, ctx context.Context) {
	why := context.Cause(ctx)
	var closed websocket.CloseError
	switch {
	case errors.Is(why, errRevoked):
		c.Close(websocket.StatusPolicyViolation, "revoked")
	case errors.As(why, &closed) && closed.Code != websocket.StatusNoStatusRcvd && closed.Code != websocket.StatusAbnormalClosure:
		c.Close(closed.Code, closed.Reason)
	default:
		c.Close(websocket.StatusGoingAway, "the other side left")
	}
}

func (s *Server) link(w http.ResponseWriter, r *http.Request) error {
	is, err := s.machine(r)
	if err != nil {
		return err
	}
	c, err := s.accept(w, r)
	if err != nil {
		return nil
	}
	ctx, stop := context.WithCancelCause(context.WithoutCancel(r.Context()))
	l := &line{make(chan any, 64), stop}
	s.mesh.mu.Lock()
	if before := s.mesh.lines[is.id]; before != nil {
		before.stop(errReplace)
	}
	s.mesh.lines[is.id] = l
	s.mesh.mu.Unlock()
	// It was taken off while it dialled.
	if _, err := s.machine(r); err != nil {
		stop(errRevoked)
	}
	s.seen(is)
	s.tell(is.account)
	s.tellWho(is.account)

	go func() {
		// What a line says back is only that it is there.
		_, _, err := c.Read(context.Background())
		if err == nil {
			err = errors.New("a line does not speak")
		}
		stop(err)
	}()
	for beats := time.NewTicker(beat); ctx.Err() == nil; {
		select {
		case what := <-l.say:
			b, _ := json.Marshal(what)
			if err := write(c, b); err != nil {
				stop(err)
			}
		case <-beats.C:
			alive, cancel := context.WithTimeout(context.Background(), beat)
			if err := c.Ping(alive); err != nil {
				stop(err)
			}
			cancel()
		case <-ctx.Done():
			beats.Stop()
		}
	}
	end(c, ctx)

	s.mesh.mu.Lock()
	mine := s.mesh.lines[is.id] == l
	if mine {
		delete(s.mesh.lines, is.id)
	}
	s.mesh.mu.Unlock()
	if mine {
		// Without its line nobody can take a device off it, so what came through ends too.
		s.mesh.cut(func(p pass) bool { return p.machine == is.id })
		s.seen(is)
		s.tell(is.account)
	}
	return nil
}

func (s *Server) seen(is machine) {
	_, _ = s.run("UPDATE machines SET seen = ? WHERE id = ?", s.ms(), is.id)
}

func write(c *websocket.Conn, b []byte) error {
	ctx, cancel := context.WithTimeout(context.Background(), answerIn)
	defer cancel()
	return c.Write(ctx, websocket.MessageText, b)
}

// back: a Moe answers a call that was made to it, and to no other.
func (s *Server) answer(w http.ResponseWriter, r *http.Request) error {
	is, err := s.machine(r)
	if err != nil {
		return err
	}
	var n uint64
	if err := json.Unmarshal([]byte(r.PathValue("call")), &n); err != nil {
		return no{http.StatusNotFound, "gone"}
	}
	s.mesh.mu.Lock()
	waits, there := s.mesh.calls[n]
	if there = there && waits.machine == is.id; there {
		delete(s.mesh.calls, n)
	}
	s.mesh.mu.Unlock()
	if !there {
		return no{http.StatusNotFound, "gone"}
	}
	c, err := s.accept(w, r)
	if err != nil {
		return nil
	}
	c.SetReadLimit(answerMost)
	waits.back <- c
	return nil
}

// to opens a machine for a device of its account, or for another machine of it.
func (s *Server) to(w http.ResponseWriter, r *http.Request) error {
	// A page that is on one machine asks for the next one under it: only the last is the one it wants.
	path := strings.Split(r.PathValue("path"), "/to/")
	id := path[len(path)-1]
	who, name, err := s.caller(r)
	if err != nil {
		return err
	}
	var account string
	err = s.db.QueryRow("SELECT account FROM machines WHERE id = ?", id).Scan(&account)
	if err != nil && !errors.Is(err, sql.ErrNoRows) {
		return err
	}
	if account != who.account || account == "" || id == who.id {
		return no{http.StatusNotFound, "gone"}
	}

	p := &pass{session: who.id, account: who.account, machine: id}
	c, err := s.call(r.Context(), p, map[string]any{"device": who.id, "name": name, "scope": "control"}, func() error {
		// It was taken off while it asked.
		_, _, err := s.caller(r)
		return err
	})
	if err != nil {
		return err
	}
	defer c.close()
	here, err := s.accept(w, r)
	if err != nil {
		c.there.CloseNow()
		return nil
	}
	c.join(here)
	return nil
}

// view opens a view for who has its link. This server does not know which links are good, and does not read the key: that is the first thing the
// guest says to the Moe, which rules it. What is known here is that the machine is there, and that few come at once.
func (s *Server) view(w http.ResponseWriter, r *http.Request) error {
	here, err := s.accept(w, r)
	if err != nil {
		return nil
	}
	defer here.CloseNow()
	p := &pass{machine: r.PathValue("id"), guest: true}
	err = s.db.QueryRow("SELECT account FROM machines WHERE id = ?", p.machine).Scan(&p.account)
	if errors.Is(err, sql.ErrNoRows) {
		here.Close(websocket.StatusPolicyViolation, "ended")
		return nil
	}
	if err != nil {
		return err
	}
	// A page is told why by the end of its socket: of a refusal before it, it hears nothing.
	c, err := s.call(r.Context(), p, map[string]any{"guest": true}, func() error { return nil })
	if err != nil {
		here.Close(websocket.StatusTryAgainLater, "away")
		return nil
	}
	defer c.close()
	c.join(here)
	return nil
}

// called is a Moe that dialled back for a pass.
type called struct {
	there *websocket.Conn
	ctx   context.Context
	stop  context.CancelCauseFunc
	close func()
}

// call asks the machine of p to dial back, and tells it for whom. `still` is asked once p can be cut.
func (s *Server) call(asked context.Context, p *pass, whom map[string]any, still func() error) (*called, error) {
	ctx, stop := context.WithCancelCause(context.WithoutCancel(asked))
	p.stop = stop
	made := call{p.machine, make(chan *websocket.Conn, 1)}
	s.mesh.mu.Lock()
	l := s.mesh.lines[p.machine]
	open, most := 0, openMost
	if p.guest {
		most = guestsMost
	} else if p.site {
		most = siteMost
	}
	for other := range s.mesh.passes {
		if other.guest == p.guest && other.site == p.site && other.account == p.account {
			open++
		}
	}
	if l == nil || open >= most {
		s.mesh.mu.Unlock()
		stop(nil)
		return nil, no{http.StatusServiceUnavailable, "away"}
	}
	s.mesh.last++
	n := s.mesh.last
	s.mesh.calls[n], s.mesh.passes[p] = made, true
	whom["open"] = n
	told := l.tell(whom)
	s.mesh.mu.Unlock()
	c := &called{ctx: ctx, stop: stop, close: func() {
		s.mesh.mu.Lock()
		delete(s.mesh.calls, n)
		delete(s.mesh.passes, p)
		s.mesh.mu.Unlock()
		stop(nil)
		// It may have come at the very end.
		select {
		case late := <-made.back:
			late.CloseNow()
		default:
		}
	}}
	if err := still(); err != nil {
		c.close()
		return nil, err
	}
	select {
	case c.there = <-made.back:
	case <-time.After(answerIn):
	case <-asked.Done():
	case <-ctx.Done():
	}
	if !told || c.there == nil {
		c.close()
		return nil, no{http.StatusServiceUnavailable, "away"}
	}
	return c, nil
}

// join passes what the two say until one of them ends it, or it is cut.
func (c *called) join(here *websocket.Conn) {
	var both sync.WaitGroup
	both.Go(func() { c.stop(pour(here, c.there)) })
	both.Go(func() { c.stop(pour(c.there, here)) })
	<-c.ctx.Done()
	var ends sync.WaitGroup
	ends.Go(func() { end(here, c.ctx) })
	ends.Go(func() { end(c.there, c.ctx) })
	ends.Wait()
	both.Wait()
}

// caller is the device that asks, or the machine.
func (s *Server) caller(r *http.Request) (session, string, error) {
	if r.Header.Get("Authorization") != "" {
		is, err := s.machine(r)
		return session{is.id, is.account}, is.name, err
	}
	is, err := s.session(r)
	if err != nil {
		return is, "", err
	}
	var name string
	err = s.db.QueryRow("SELECT name FROM sessions WHERE id = ?", is.id).Scan(&name)
	if errors.Is(err, sql.ErrNoRows) {
		err = errOut
	}
	return is, name, err
}

// pour passes a message at a time, and waits for who reads slowly: nothing piles up here. Each goes on whole, in one frame: what comes in more
// than one, Safari gives to its page cut, and ends the connection, when the network is not that of this same computer. It ends when one of the
// two is closed (`end`), and not by a context: that one would drop the connection before the reason went out.
func pour(from, to *websocket.Conn) error {
	ctx := context.Background()
	for {
		kind, all, err := from.Read(ctx)
		if err != nil {
			return err
		}
		if err := to.Write(ctx, kind, all); err != nil {
			return err
		}
	}
}

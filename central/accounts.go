package main

import (
	"database/sql"
	"errors"
	"io"
	"net/http"
	"time"
)

const (
	// sessionLife: a device that is not used for this long signs in again.
	sessionLife = 90 * 24 * time.Hour
	codeLife    = 7 * 24 * time.Hour
	// wait is from the press to GitHub, Google or the finger, and back.
	wait = 10 * time.Minute
	// wrongMost is of one address in an hour. The code alone holds: it is one in 41 million million.
	wrongMost = 20
)

// Nothing that opens a door is kept as it is: of a session, a code and a sign-in under way there is only the hash. Times are in milliseconds.
const tables = `
CREATE TABLE IF NOT EXISTS accounts (id TEXT PRIMARY KEY, name TEXT NOT NULL, photo BLOB, photo_at INTEGER, owner INTEGER NOT NULL DEFAULT 0, made INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS ways (way TEXT NOT NULL, subject TEXT NOT NULL, account TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE, label TEXT NOT NULL, made INTEGER NOT NULL, PRIMARY KEY (way, subject)) STRICT;
CREATE TABLE IF NOT EXISTS passkeys (id TEXT PRIMARY KEY, account TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE, credential BLOB NOT NULL, label TEXT NOT NULL, made INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS sessions (hash TEXT PRIMARY KEY, id TEXT NOT NULL UNIQUE, account TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE, name TEXT NOT NULL, made INTEGER NOT NULL, seen INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS codes (hash TEXT PRIMARY KEY, id TEXT NOT NULL UNIQUE, account TEXT REFERENCES accounts(id) ON DELETE CASCADE, until INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS machines (id TEXT PRIMARY KEY, account TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE, name TEXT NOT NULL, kind TEXT NOT NULL, hash TEXT NOT NULL UNIQUE, made INTEGER NOT NULL, seen INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS waiting (hash TEXT PRIMARY KEY, kind TEXT NOT NULL, data BLOB NOT NULL, until INTEGER NOT NULL) STRICT;
`

func open(file string) (*sql.DB, error) {
	db, err := sql.Open("sqlite", "file:"+file+"?_pragma=journal_mode(WAL)&_pragma=foreign_keys(1)&_pragma=secure_delete(1)&_pragma=busy_timeout(5000)")
	if err != nil {
		return nil, err
	}
	// One at a time, so each statement is whole: what works once is spent by the statement that finds it.
	db.SetMaxOpenConns(1)
	if _, err = db.Exec(tables); err != nil {
		return db, err
	}
	// What a machine calls itself, once a person gave it another name (card MOE-1415). Empty: it still has its own.
	var has bool
	if err = db.QueryRow("SELECT COUNT(*) > 0 FROM pragma_table_info('machines') WHERE name = 'host'").Scan(&has); err == nil && !has {
		_, err = db.Exec("ALTER TABLE machines ADD COLUMN host TEXT NOT NULL DEFAULT ''")
	}
	return db, err
}

func (s *Server) ms() int64 { return s.now().UnixMilli() }

// run says whether it changed something.
func (s *Server) run(query string, args ...any) (bool, error) {
	is, err := s.db.Exec(query, args...)
	if err != nil {
		return false, err
	}
	n, err := is.RowsAffected()
	return n > 0, err
}

// must is run, for what has to be there.
func (s *Server) must(w http.ResponseWriter, query string, args ...any) error {
	if there, err := s.run(query, args...); err != nil || !there {
		return or(err, no{http.StatusNotFound, "gone"})
	}
	return done(w)
}

// all reads a list, each line by scan.
func all[T any](s *Server, query string, scan func(*sql.Rows, *T) error, args ...any) ([]T, error) {
	rows, err := s.db.Query(query, args...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	list := []T{}
	for rows.Next() {
		var is T
		if err := scan(rows, &is); err != nil {
			return nil, err
		}
		list = append(list, is)
	}
	return list, rows.Err()
}

type account struct {
	ID    string `json:"id"`
	Name  string `json:"name"`
	Photo *int64 `json:"photo"`
	Owner bool   `json:"owner"`
}

func (s *Server) account(id string) (account, error) {
	is := account{ID: id}
	err := s.db.QueryRow("SELECT name, photo_at, owner FROM accounts WHERE id = ?", id).Scan(&is.Name, &is.Photo, &is.Owner)
	if errors.Is(err, sql.ErrNoRows) {
		err = no{http.StatusNotFound, "gone"}
	}
	return is, err
}

func (s *Server) newAccount(id, name string, owner bool) error {
	// Two people may type the setup code at the same moment: one of them is the owner.
	made, err := s.run("INSERT INTO accounts (id, name, owner, made) SELECT ?, ?, ?, ? WHERE NOT ? OR NOT EXISTS (SELECT 1 FROM accounts)", id, first(name, "?"), owner, s.ms(), owner)
	if err == nil && !made {
		err = no{http.StatusForbidden, "code"}
	}
	return err
}

// ---- who is in ----

type session struct {
	id, account string
}

var errOut = no{http.StatusUnauthorized, "out"}

func (s *Server) session(r *http.Request) (session, error) {
	var is session
	var seen int64
	now := s.now()
	err := s.db.QueryRow("SELECT id, account, seen FROM sessions WHERE hash = ? AND seen > ?", hash(cookie(r, "moe")), now.Add(-sessionLife).UnixMilli()).Scan(&is.id, &is.account, &seen)
	if errors.Is(err, sql.ErrNoRows) {
		return is, errOut
	}
	// Not at each request: a write is a write.
	if err == nil && now.UnixMilli()-seen > (10*time.Minute).Milliseconds() {
		_, err = s.run("UPDATE sessions SET seen = ? WHERE id = ?", now.UnixMilli(), is.id)
	}
	return is, err
}

// enter: the device is in from here on. What it was in before ends: another account may be asked for from the same browser.
func (s *Server) enter(w http.ResponseWriter, r *http.Request, account string) error {
	token := random(32)
	if before, err := s.session(r); err == nil {
		s.mesh.cut(func(p pass) bool { return p.session == before.id })
	}
	if _, err := s.run("DELETE FROM sessions WHERE hash = ? OR seen < ?", hash(cookie(r, "moe")), s.now().Add(-sessionLife).UnixMilli()); err != nil {
		return err
	}
	if _, err := s.run("INSERT INTO sessions (hash, id, account, name, made, seen) VALUES (?, ?, ?, ?, ?, ?)", hash(token), random(9), account, device(r), s.ms(), s.ms()); err != nil {
		return err
	}
	setCookie(w, "moe", token, int(sessionLife.Seconds()))
	setCookie(w, "who", "", 0)
	return nil
}

func (s *Server) leave(w http.ResponseWriter, mine session, id string) error {
	if id == mine.id {
		setCookie(w, "moe", "", 0)
	}
	gone, err := s.run("DELETE FROM sessions WHERE id = ? AND account = ?", id, mine.account)
	if err != nil || !gone {
		return or(err, no{http.StatusNotFound, "gone"})
	}
	s.mesh.cut(func(p pass) bool { return p.session == id })
	return done(w)
}

// ---- codes ----

type tries struct {
	n     int
	until time.Time
}

// opened is what a code opens: an account that is ready, or a new one.
type opened struct {
	account string
	owner   bool
	hash    string
}

func (s *Server) opens(code string, r *http.Request) (opened, error) {
	from, now := s.from(r), s.now()
	s.mu.Lock()
	defer s.mu.Unlock()
	tried := s.wrong[from]
	if !tried.until.After(now) {
		tried = tries{until: now.Add(time.Hour)}
	}
	if tried.n >= wrongMost {
		return opened{}, no{http.StatusTooManyRequests, "wait"}
	}
	code = letters(code)
	is := opened{hash: hash(code)}
	if s.setup != "" && is.hash == hash(s.setup) {
		var n int
		if err := s.db.QueryRow("SELECT count(*) FROM accounts").Scan(&n); err != nil || n == 0 {
			is.owner = true
			return is, err
		}
	}
	var account sql.NullString
	err := s.db.QueryRow("SELECT account FROM codes WHERE hash = ? AND until > ?", is.hash, now.UnixMilli()).Scan(&account)
	if errors.Is(err, sql.ErrNoRows) {
		if len(s.wrong) > 10_000 {
			clear(s.wrong)
		}
		tried.n++
		s.wrong[from] = tried
		err = no{http.StatusForbidden, "code"}
	}
	is.account = account.String
	return is, err
}

// makes spends an invite, which makes one account. The code of a ready one goes on, for whoever it is shown to, until its day or until the
// owner ends it.
func (s *Server) makes(is opened, id, name string) error {
	if !is.owner {
		if spent, err := s.run("DELETE FROM codes WHERE hash = ? AND account IS NULL AND until > ?", is.hash, s.ms()); err != nil || !spent {
			return or(err, no{http.StatusForbidden, "code"})
		}
	}
	return s.newAccount(id, name, is.owner)
}

func (s *Server) join(w http.ResponseWriter, r *http.Request) error {
	asked, err := read[struct{ Code string }](r)
	if err != nil {
		return err
	}
	is, err := s.opens(asked.Code, r)
	if err != nil {
		return err
	}
	if is.account != "" {
		if err := s.enter(w, r, is.account); err != nil {
			return err
		}
		return done(w)
	}
	who, err := take[person](s, "who", cookie(r, "who"))
	if errors.Is(err, errLate) {
		// The code is right, and nobody is there yet: the page now asks how they want to come in.
		return say(w, http.StatusOK, map[string]bool{"choose": true})
	}
	if err != nil {
		return err
	}
	account := random(16)
	if err := s.makes(is, account, clean(who.Name)); err != nil {
		return err
	}
	if err := s.enter(w, r, account); err != nil {
		return err
	}
	if err := s.keepWay(r.Context(), account, who); err != nil {
		return err
	}
	return done(w)
}

// ---- the person's own page ----

func (s *Server) me(w http.ResponseWriter, r *http.Request) error {
	names := []string{}
	for _, way := range s.offered {
		names = append(names, way.name)
	}
	mine, err := s.session(r)
	if errors.Is(err, errOut) {
		is := map[string]any{"offered": names}
		who, err := look[person](s, "who", cookie(r, "who"))
		if err == nil {
			is["who"] = map[string]string{"way": who.Way, "label": who.Label}
		} else if !errors.Is(err, errLate) {
			return err
		}
		return say(w, http.StatusOK, is)
	}
	if err != nil {
		return err
	}
	type line struct {
		ID    string `json:"id"`
		Label string `json:"label"`
		At    int64  `json:"at"`
		Here  bool   `json:"here,omitempty"`
	}
	list := func(query string, args ...any) []line {
		lines, e := all(s, query, func(r *sql.Rows, l *line) error { return r.Scan(&l.ID, &l.Label, &l.At, &l.Here) }, args...)
		err = errors.Join(err, e)
		return lines
	}
	is, e := s.account(mine.account)
	err = errors.Join(err, e)
	computers, e := s.machines(mine.account)
	err = errors.Join(err, e)
	body := map[string]any{
		"machines": computers,
		"offered":  names,
		"account":  is,
		"ways":     list("SELECT way, label, made, 0 FROM ways WHERE account = ? ORDER BY made", is.ID),
		"passkeys": list("SELECT id, label, made, 0 FROM passkeys WHERE account = ? ORDER BY made", is.ID),
		"devices":  list("SELECT id, name, seen, id = ? AS here FROM sessions WHERE account = ? ORDER BY here DESC, seen DESC", mine.id, is.ID),
	}
	if err != nil {
		return err
	}
	return say(w, http.StatusOK, body)
}

func newName(r *http.Request) (string, error) {
	asked, err := read[struct{ Name string }](r)
	name := clean(asked.Name)
	if err == nil && name == "" {
		err = no{http.StatusBadRequest, "name"}
	}
	return name, err
}

func (s *Server) rename(w http.ResponseWriter, r *http.Request, id string) error {
	name, err := newName(r)
	if err != nil {
		return err
	}
	defer s.tellWho(id)
	return s.must(w, "UPDATE accounts SET name = ? WHERE id = ?", name, id)
}

func (s *Server) nameDevice(w http.ResponseWriter, r *http.Request, mine session) error {
	name, err := newName(r)
	if err != nil {
		return err
	}
	return s.must(w, "UPDATE sessions SET name = ? WHERE id = ? AND account = ?", name, r.PathValue("id"), mine.account)
}

func (s *Server) setPhoto(w http.ResponseWriter, r *http.Request, id string) error {
	defer s.tellWho(id)
	if r.Method == http.MethodDelete {
		return s.must(w, "UPDATE accounts SET photo = NULL, photo_at = NULL WHERE id = ?", id)
	}
	photo, err := io.ReadAll(r.Body)
	if err != nil {
		return err
	}
	if photoType(photo) == "" {
		return no{http.StatusUnsupportedMediaType, "photo"}
	}
	return s.must(w, "UPDATE accounts SET photo = ?, photo_at = ? WHERE id = ?", photo, s.ms(), id)
}

func (s *Server) photo(w http.ResponseWriter, r *http.Request, mine session) error {
	id := r.PathValue("id")
	if id != mine.account {
		if is, err := s.account(mine.account); err != nil || !is.Owner {
			return or(err, no{http.StatusNotFound, "gone"})
		}
	}
	var photo []byte
	err := s.db.QueryRow("SELECT photo FROM accounts WHERE id = ?", id).Scan(&photo)
	if errors.Is(err, sql.ErrNoRows) {
		err = nil
	}
	if err != nil || photo == nil {
		return or(err, no{http.StatusNotFound, "gone"})
	}
	w.Header().Set("Content-Type", photoType(photo))
	// The address has the time of the photo in it, so another photo is another address.
	w.Header().Set("Cache-Control", "private, max-age=31536000, immutable")
	_, err = w.Write(photo)
	return err
}

// forget takes a way in off. The last one stays, or the account is shut for ever.
func (s *Server) forget(table, by string) func(http.ResponseWriter, *http.Request, session) error {
	const more = " AND (SELECT count(*) FROM ways WHERE account = ?1) + (SELECT count(*) FROM passkeys WHERE account = ?1) > 1"
	return func(w http.ResponseWriter, r *http.Request, mine session) error {
		gone, err := s.run("DELETE FROM "+table+" WHERE account = ?1 AND "+by+" = ?2"+more, mine.account, r.PathValue("id"))
		if err != nil || !gone {
			return or(err, no{http.StatusConflict, "last"})
		}
		return done(w)
	}
}

// ---- the owner's panel ----

func (s *Server) accounts(w http.ResponseWriter, _ *http.Request) error {
	type code struct {
		ID      string `json:"id"`
		Until   int64  `json:"until"`
		account sql.NullString
	}
	type line struct {
		account
		Made  int64  `json:"made"`
		Seen  *int64 `json:"seen"`
		Ways  int    `json:"ways"`
		Codes []code `json:"codes"`
	}
	codes, err := all(s, "SELECT id, account, until FROM codes WHERE until > ? ORDER BY until", func(r *sql.Rows, c *code) error { return r.Scan(&c.ID, &c.account, &c.Until) }, s.ms())
	if err != nil {
		return err
	}
	of := map[string][]code{"": {}}
	for _, c := range codes {
		of[c.account.String] = append(of[c.account.String], c)
	}
	lines, err := all(s, `SELECT id, name, photo_at, owner, made, (SELECT max(seen) FROM sessions WHERE account = a.id),
		(SELECT count(*) FROM ways WHERE account = a.id) + (SELECT count(*) FROM passkeys WHERE account = a.id)
		FROM accounts a ORDER BY owner DESC, made`, func(r *sql.Rows, l *line) error {
		err := r.Scan(&l.ID, &l.Name, &l.Photo, &l.Owner, &l.Made, &l.Seen, &l.Ways)
		l.Codes = append([]code{}, of[l.ID]...)
		return err
	})
	if err != nil {
		return err
	}
	return say(w, http.StatusOK, map[string]any{"accounts": lines, "invites": of[""]})
}

// ready makes a person who is there before anybody comes in: to show Moe to somebody.
func (s *Server) ready(w http.ResponseWriter, r *http.Request) error {
	name, err := newName(r)
	if err != nil {
		return err
	}
	id := random(16)
	if err := s.newAccount(id, name, false); err != nil {
		return err
	}
	return s.give(w, &id)
}

// give makes a code: to a ready account, or an invite when there is none.
func (s *Server) give(w http.ResponseWriter, account *string) error {
	code, until := newCode(), s.now().Add(codeLife).UnixMilli()
	if _, err := s.run("DELETE FROM codes WHERE until < ?", s.ms()); err != nil {
		return err
	}
	if _, err := s.run("INSERT INTO codes (hash, id, account, until) VALUES (?, ?, ?, ?)", hash(code), random(9), account, until); err != nil {
		return err
	}
	return say(w, http.StatusCreated, map[string]any{"account": account, "code": code, "until": until})
}

func (s *Server) endCode(w http.ResponseWriter, r *http.Request) error {
	return s.must(w, "DELETE FROM codes WHERE id = ?", r.PathValue("id"))
}

func (s *Server) erase(w http.ResponseWriter, _ *http.Request, id string) error {
	computers, err := s.machines(id)
	if err != nil {
		return err
	}
	if _, err := s.run("DELETE FROM accounts WHERE id = ?", id); err != nil {
		return err
	}
	var ids []string
	for _, c := range computers {
		ids = append(ids, c.ID)
	}
	s.mesh.cut(func(p pass) bool { return p.account == id }, ids...)
	return done(w)
}

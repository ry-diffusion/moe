package main

import (
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"math/big"
	"net/http"
	"regexp"
	"strings"
	"unicode"
)

const photoMost = 512 << 10

var base64url = base64.RawURLEncoding

func random(n int) string {
	b := make([]byte, n)
	rand.Read(b)
	return base64url.EncodeToString(b)
}

// hash is what is kept of a secret: who reads the store cannot use it.
func hash(secret string) string {
	sum := sha256.Sum256([]byte(secret))
	return base64url.EncodeToString(sum[:])
}

// alphabet is the one of the pairing code (ADR 0193), which nobody misreads: no I, L or O.
const alphabet = "ABCDEFGHJKMNPQRSTUVWXYZ"

func newCode() string {
	code := make([]byte, 10)
	for i := range code {
		n, _ := rand.Int(rand.Reader, big.NewInt(int64(len(alphabet))))
		code[i] = alphabet[n.Int64()]
	}
	return string(code)
}

// letters takes a code as a person types it.
func letters(code string) string {
	return strings.Map(func(r rune) rune {
		if r < unicode.MaxASCII && (unicode.IsLetter(r) || unicode.IsDigit(r)) {
			return unicode.ToUpper(r)
		}
		return -1
	}, code)
}

// clean is a name as a person writes it: one line, and not a page of it.
func clean(name string) string {
	name = strings.Map(func(r rune) rune {
		if unicode.Is(unicode.C, r) {
			return ' '
		}
		return r
	}, name)
	all := []rune(strings.Join(strings.Fields(name), " "))
	return strings.TrimSpace(string(all[:min(len(all), 60)]))
}

// photoType is by what it is, not by what it says it is. An SVG is a page with scripts, so it is none of them.
func photoType(b []byte) string {
	switch is := http.DetectContentType(b); is {
	case "image/jpeg", "image/png", "image/webp":
		return is
	}
	return ""
}

var (
	machines = regexp.MustCompile(`iPhone|iPad|Android|Mac|Windows|Linux`)
	browsers = []struct{ sign, name string }{{"Edg", "Edge"}, {"Firefox", "Firefox"}, {"FxiOS", "Firefox"}, {"Chrome", "Chrome"}, {"CriOS", "Chrome"}, {"Safari", "Safari"}}
)

// device is what somebody sees in the list of their devices.
func device(r *http.Request) string {
	agent := r.UserAgent()
	name := first(machines.FindString(agent), "?")
	// An Android says Linux first.
	if strings.Contains(agent, "Android") {
		name = "Android"
	}
	for _, b := range browsers {
		if strings.Contains(agent, b.sign) {
			return name + ", " + b.name
		}
	}
	return name
}

func setCookie(w http.ResponseWriter, name, value string, seconds int) {
	if value == "" {
		seconds = -1
	}
	// Lax and not Strict: the way back from GitHub is a link of another site, and has to carry them.
	http.SetCookie(w, &http.Cookie{Name: "__Host-" + name, Value: value, Path: "/", MaxAge: seconds, Secure: true, HttpOnly: true, SameSite: http.SameSiteLaxMode})
}

func cookie(r *http.Request, name string) string {
	c, err := r.Cookie("__Host-" + name)
	if err != nil {
		return ""
	}
	return c.Value
}

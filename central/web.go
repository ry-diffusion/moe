package main

import (
	"bytes"
	"mime"
	"net/http"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"strings"
)

// The page of Moe itself, at /app: the bundle that `scripts/build-web-app.sh` makes, as the daemon serves it (`crates/moe-daemon/src/web.rs`). It is
// of whoever asks for it and has nothing of anybody: what it opens, it opens as the account that is in.

const webPolicy = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; object-src 'none'"

// home is where the app of a phone's first screen opens, from whichever page it was put there.
var home = regexp.MustCompile(`"(id|start_url)": *"/"`)

// web serves the folder. With none, as in the tests and before the first bundle, there is only the account.
func (s *Server) webFrom(dir string) func(http.ResponseWriter, *http.Request) error {
	return func(w http.ResponseWriter, r *http.Request) error {
		name := path.Clean(r.URL.Path)
		gone := no{http.StatusNotFound, "gone"}
		switch name {
		case "/app":
			name = "/index.html"
		case "/app.json":
			// The page of the account names it too, and does not know its hash.
			all, _ := filepath.Glob(filepath.Join(dir, "assets", "app-*.json"))
			if dir == "" || len(all) != 1 {
				return gone
			}
			name = "/assets/" + filepath.Base(all[0])
		}
		// Clean leaves no way up, and the names of a bundle have no dot first.
		if dir == "" || strings.Contains(name, "/.") {
			return gone
		}
		file := filepath.Join(dir, filepath.FromSlash(name))
		h := w.Header()
		h.Set("Vary", "Accept-Encoding")
		body, err := []byte(nil), error(nil)
		if strings.Contains(r.Header.Get("Accept-Encoding"), "br") {
			if body, err = os.ReadFile(file + ".br"); err == nil {
				h.Set("Content-Encoding", "br")
			}
		}
		if body == nil {
			if body, err = os.ReadFile(file); err != nil {
				return gone
			}
		}
		ext := path.Ext(name)
		if ext == ".json" {
			body = home.ReplaceAll(body, []byte(`"$1": "/app"`))
		}
		h.Set("Content-Type", first(mime.TypeByExtension(ext), "application/octet-stream"))
		h.Set("Content-Security-Policy", webPolicy)
		h.Set("Cross-Origin-Opener-Policy", "same-origin")
		h.Set("Cross-Origin-Embedder-Policy", "require-corp")
		h.Set("Cross-Origin-Resource-Policy", "same-origin")
		// The name of an asset has the hash of what is in it.
		if strings.HasPrefix(r.URL.Path, "/assets/") {
			h.Set("Cache-Control", "public, max-age=31536000, immutable")
		}
		_, err = bytes.NewReader(body).WriteTo(w)
		return err
	}
}

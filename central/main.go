// The central server of a person's Moes: who they are, and which of their devices are in.
// What it is for and what it does not do: docs/specs/2026-12-27-a-central-server.md.
package main

import (
	"context"
	"errors"
	"log"
	"net"
	"net/http"
	"os"
	"os/signal"
	"path/filepath"
	"syscall"
	"time"
)

func main() {
	log.SetOutput(os.Stdout)
	env := os.Getenv
	// A container keeps nothing between two versions: with no volume every account would go at the next one.
	railway := env("RAILWAY_ENVIRONMENT_ID") != ""
	data := first(env("MOE_DATA"), env("RAILWAY_VOLUME_MOUNT_PATH"))
	if railway && data == "" {
		log.Fatal("this service has no volume: add one, or every account is lost at the next deploy")
	}
	data = first(data, "data")
	if err := os.MkdirAll(data, 0o700); err != nil {
		log.Fatal(err)
	}
	s, err := New(Config{
		Address: env("MOE_ADDRESS"),
		Front:   env("MOE_FRONT"), FrontKey: env("MOE_FRONT_KEY"),
		Views:  env("MOE_APPS"),
		File:   filepath.Join(data, "central.db"),
		Setup:  env("MOE_SETUP"),
		GitHub: Keys{env("GITHUB_ID"), env("GITHUB_SECRET")},
		Google: Keys{env("GOOGLE_ID"), env("GOOGLE_SECRET")},
		Web:    first(env("MOE_WEB"), "web"),
	})
	if err != nil {
		log.Fatal(err)
	}
	if railway {
		// Railway writes it itself; anywhere else a client could.
		s.from = func(r *http.Request) string {
			// Everybody who comes by the pages comes from the same place, which says who each one is.
			if s.fronted(r) {
				return r.Header.Get("X-Moe-Client")
			}
			return r.Header.Get("X-Real-Ip")
		}
	}

	door := &http.Server{
		Addr:              net.JoinHostPort("", first(env("PORT"), "8787")),
		Handler:           s,
		ReadHeaderTimeout: 10 * time.Second,
		ReadTimeout:       30 * time.Second,
		IdleTimeout:       2 * time.Minute,
	}
	stop, done := signal.NotifyContext(context.Background(), syscall.SIGTERM, syscall.SIGINT)
	defer done()
	go func() {
		<-stop.Done()
		last, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		_ = door.Shutdown(last)
	}()
	log.Println("the central is up at", s.address)
	if err := door.ListenAndServe(); !errors.Is(err, http.ErrServerClosed) {
		log.Fatal(err)
	}
	if err := s.db.Close(); err != nil {
		log.Fatal(err)
	}
}

func first(all ...string) string {
	for _, s := range all {
		if s != "" {
			return s
		}
	}
	return ""
}

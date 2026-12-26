# 0191. A private network without HTTPS may reach the page

Status: accepted (2026-12-26). Card MOE-1291. Amends 0101 (the browser client enters by cookie).

## Context

The page of Moe for a phone asked for HTTPS: the cookie with the device's token was always `Secure`, and a browser throws such a cookie away on `http://`. A network of Headscale, the open server of Tailscale, gives no certificates, so on it a phone could pair and never enter. The person asked for the requirement to go.

## Decision

- An `http://` origin that the operator wrote in the allowlist gets its two cookies without `Secure`. They keep `HttpOnly` (the credential), `SameSite=Strict` and their paths. An `https://` origin gets them as before.
- Nothing is allowed by default, as before: no origin, no page.
- The command the settings show serves the page with `tailscale serve --http`, which works on Tailscale and on Headscale. The listener stays on the loopback address.

## Why this is enough there

WireGuard encrypts the way between two devices of the network, so nobody on the road reads the cookie. What is lost: another page on the same host name and another port, over plain HTTP, would receive the cookie too, so that host should serve nothing of others; and a browser without HTTPS turns off WebGPU, so the page is drawn by the processor of the phone, more slowly.

## Options

- A certificate of our own that each phone installs: more steps, and a key that signs anything has to be kept.
- A name in a public domain with a real certificate: better, and it needs the DNS of the person. It can come later with no change here.

// Starts moe-rune-web. A file of its own because the CSP forbids inline script; the build writes the hashed names over the two placeholders. The
// socket is the daemon's own /v1, and the device is known by the HttpOnly cookie of the pairing page (ADR 0101): there is no token here.
import init, { start } from "/assets/__GLUE__";
// The entries of a page that was loaded before are not of this one.
history.replaceState(null, "", location.pathname);
await init({ module_or_path: "/assets/__WASM__" });
start((location.protocol === "https:" ? "wss://" : "ws://") + location.host + "/v1");
document.getElementById("wait").remove();

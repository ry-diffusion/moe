// ADR 0099, 0100 and 0101: starts moe-web-app. A separate file because the CSP forbids inline script; the build script writes the hashed
// names of the glue and of the wasm over the two placeholders. The page is served by the daemon, so the socket is its own /v1; the device
// is authenticated by the HttpOnly cookie that the pairing page set, and there is no token in this page. Optional  /#ws=ws://HOST:PORT/v1  overrides the address.
import init, { start } from "/assets/__GLUE__";
const params = new URLSearchParams(location.hash.slice(1));
const own = (location.protocol === "https:" ? "wss://" : "ws://") + location.host + "/v1";
const url = params.get("ws") ?? own;
history.replaceState(null, "", location.pathname + location.search);
await init({ module_or_path: "/assets/__WASM__" });
start(url);

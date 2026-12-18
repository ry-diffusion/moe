// ADR 0099 and ADR 0100: starts moe-web-app. A separate file because the CSP forbids inline script; the build script writes the hashed
// names of the glue and of the wasm over the two placeholders. Connect with  /#ws=ws://HOST:PORT/v1&token=DEVICE_TOKEN  (the fragment never
// reaches a server and is wiped below; the dev token bridge goes away with card #543).
import init, { start } from "/assets/__GLUE__";
const params = new URLSearchParams(location.hash.slice(1));
const url = params.get("ws");
const token = params.get("token");
history.replaceState(null, "", location.pathname + location.search); // the token is read once and not left in the address bar
await init({ module_or_path: "/assets/__WASM__" });
if (url) start(url, token ?? undefined);
else document.body.textContent = "Open with #ws=ws://host:port/v1&token=...";

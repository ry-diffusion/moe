// The server of the pages of Moe (Cloudflare Workers): the pages are files, and what is not one of them is asked of the central server (`central/`),
// which knows this one by a key and is told for whom it asks. To the browser it is one address, so the cookies and the sockets are of it.
const ASKED = ["/api/", "/v1/", "/go/", "/back/", "/photo/"];

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (!ASKED.some((p) => url.pathname.startsWith(p))) return new Response("Not found", { status: 404 });
    const asks = new Request(env.CENTRAL + url.pathname + url.search, request);
    asks.headers.set("X-Moe-Front", env.FRONT_KEY);
    asks.headers.set("X-Moe-Client", request.headers.get("CF-Connecting-IP") ?? "");
    // A way back or to GitHub is for the browser to follow.
    return fetch(asks, { redirect: "manual" });
  },
};

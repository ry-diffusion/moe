// The address of the apps that are shared (`central/site.go`), where there is nothing else: all of it is asked of the central server, which is told
// that it came by here. It is a Worker of its own, with no page of ours, for what is there is code of somebody else.
export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    const asks = new Request(env.CENTRAL + url.pathname + url.search, request);
    asks.headers.set("X-Moe-Front", env.FRONT_KEY);
    asks.headers.set("X-Moe-View", "1");
    return fetch(asks, { redirect: "manual" });
  },
};

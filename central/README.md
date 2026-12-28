# The central server

One account for a person's Moes: signing in, their devices, and the owner's panel. What it is for, and what it does not do: [the spec](../docs/specs/2026-12-27-a-central-server.md).

It is one Go program with its store in one SQLite file. The page (`page/`) is inside it.

```sh
go test -race ./...
MOE_ADDRESS=http://localhost:8787 MOE_SETUP=ANYTHINGYOULIKE go run .
```

| Variable | What it is |
|---|---|
| `MOE_ADDRESS` | The address people open: `https://` and the host, nothing after it. Any other host gets a 404. |
| `MOE_SETUP` | The code of the first account, which is the owner's. It opens nothing after that. |
| `GITHUB_ID`, `GITHUB_SECRET` | An OAuth app of GitHub whose callback is `<address>/back/github`. Without both, the button is not there. |
| `GOOGLE_ID`, `GOOGLE_SECRET` | The same at Google, with `<address>/back/google`. |
| `MOE_DATA` | The folder of the store. On Railway it is the volume, and it does not start without one. |
| `MOE_FRONT`, `MOE_FRONT_KEY` | The address of the pages when they are somewhere else, and the key its server says who it is with. Then this one only answers, and leads whoever opens it there. |
| `MOE_APPS` | The address where a guest opens the app that is shared, when each has a screen of their own. It comes by the server of `MOE_FRONT`, and has nothing else in it: it is code of somebody else. Without it that way to share does not open. |
| `MOE_WEB` | The folder with the page of Moe, served at `/app`. `web` when it is not said. |
| `PORT` | 8787 when it is not said. |

`scripts/central-deploy.sh` puts the page of Moe in it and sends it to the Railway service that this folder is linked to (`railway link`).

The pages can also be at Cloudflare Workers (`site/worker.js`): `scripts/site-deploy.sh` sends them there with the app, and the Worker asks this server for the rest. To the browser it is one address.

HTTPS ends before it: put it behind something that gives a certificate. On Railway, one service with this folder, one volume, one custom domain, and Serverless off.

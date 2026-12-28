#!/bin/sh
# Sends the pages of Moe to Cloudflare Workers (site/worker.js): the ones of central/page, the app that scripts/build-web-app.sh made, and the
# pictures of scripts/site-shots.sh. What is asked and is none of them goes on to the central server.
#   MOE_FRONT=https://moe.example.com MOE_CENTRAL=https://central.example.com CLOUDFLARE_API_TOKEN=… CLOUDFLARE_ACCOUNT_ID=… \
#     sh scripts/site-deploy.sh <folder of the bundle> <folder of the pictures>
# The Worker's secret FRONT_KEY is the MOE_FRONT_KEY of the central server. With MOE_APPS, an address of its own, the apps that are shared open there
# (site/views.js): it is another Worker, `moe-views`, with the same secret.
set -eu
cd "$(dirname "$0")/.."
bundle="$1"; shots="$2"
[ -f "$bundle/manifest.json" ] && [ -f "$shots/og.jpg" ] || { echo "no bundle at $bundle or no pictures at $shots" >&2; exit 1; }
to=$(mktemp -d "${TMPDIR:-/tmp}/moe-site.XXXXXX"); trap 'rm -rf "$to"' EXIT
mkdir "$to/pages"
# What is committed, and only that.
git archive HEAD:central/page | tar -x -C "$to/pages"
git show HEAD:site/worker.js > "$to/worker.js"
mkdir "$to/views" && git show HEAD:site/views.js > "$to/views/views.js"
mkdir -p "$to/pages/shots" && cp "$shots"/* "$to/pages/shots/"
GO=$(git show HEAD:central/server.go) python3 -I - "$bundle" "$to" <<'PY'
import hashlib, json, os, pathlib, re, shutil, sys
src, to = map(pathlib.Path, sys.argv[1:]); pages = to / "pages"
for f in json.loads((src / "manifest.json").read_text())["files"]:
    name = pathlib.PurePosixPath(f["path"])
    assert not name.is_absolute() and ".." not in name.parts, name
    body = (src / name).read_bytes()
    assert hashlib.sha256(body).hexdigest() == f["sha256"], f"{name} is not the file of the manifest"
    at = pages / ("app.html" if str(name) == "index.html" else name)
    assert not at.exists(), f"{name} is there twice"
    at.parent.mkdir(parents=True, exist_ok=True)
    if re.fullmatch(r"assets/app-[0-9a-f]+\.json", str(name)):
        # The app opens at /app, from whichever page it was put on a first screen (`central/web.go`).
        body = re.sub(rb'"(id|start_url)": *"/"', rb'"\1": "/app"', body)
        (pages / "app.json").write_bytes(body)
    if len(body) > 20 << 20:
        # The Worker unpacks nothing: every browser that runs it takes it like this.
        small = pathlib.Path(f"{src / name}.br").read_bytes()
        assert hashlib.sha256(small).hexdigest() == f["br_sha256"], f"{name}.br is not the file of the manifest"
        at, body = pathlib.Path(f"{at}.br"), small
    at.write_bytes(body)
assert (pages / "app.json").exists() and (pages / "index.html").exists()
common = "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self' blob:; connect-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
app = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; object-src 'none'"
views = os.environ.get("MOE_APPS", "")
assert re.fullmatch(r"(https://[a-z0-9.-]+)?", views), "MOE_APPS is https:// and a host"
# The page of a guest draws somebody's page, and has a frame of that one address: `guestPolicy` in central/server.go.
guest = re.search(r'const guestPolicy = "([^"]+)"', os.environ["GO"]).group(1) + (f"; frame-src {views}" if views else "")
framed = f"/v/*\n  ! Content-Security-Policy\n  Content-Security-Policy: {guest}\n"
(pages / "_headers").write_text(f"""/*
  Content-Security-Policy: {common}
  Strict-Transport-Security: max-age=31536000
  X-Content-Type-Options: nosniff
  Referrer-Policy: no-referrer
  Cross-Origin-Resource-Policy: same-origin
/app
  ! Content-Security-Policy
  Content-Security-Policy: {app}
  Cross-Origin-Opener-Policy: same-origin
  Cross-Origin-Embedder-Policy: require-corp
{framed}/assets/*
  Cross-Origin-Embedder-Policy: require-corp
  Cache-Control: public, max-age=31536000, immutable
/fonts/*
  Cache-Control: public, max-age=31536000, immutable
""")
host = os.environ["MOE_FRONT"].removeprefix("https://")
assert re.fullmatch(r"[a-z0-9.-]+", host), "MOE_FRONT is https:// and a host"
(to / "wrangler.json").write_text(json.dumps({
    "name": "moe", "main": "worker.js", "compatibility_date": "2026-12-01", "workers_dev": False, "preview_urls": False,
    "assets": {"directory": "pages", "binding": "ASSETS", "html_handling": "auto-trailing-slash", "not_found_handling": "none"},
    "routes": [{"pattern": host, "custom_domain": True}],
    "vars": {"CENTRAL": os.environ["MOE_CENTRAL"]}, "observability": {"enabled": True},
}))
if views:
    (to / "views" / "wrangler.json").write_text(json.dumps({
        "name": "moe-views", "main": "views.js", "compatibility_date": "2026-12-01", "workers_dev": False, "preview_urls": False,
        "routes": [{"pattern": views.removeprefix("https://"), "custom_domain": True}],
        "vars": {"CENTRAL": os.environ["MOE_CENTRAL"]}, "observability": {"enabled": True},
    }))
PY
du -sh "$to/pages" | cut -f1
cd "$to" && WRANGLER_SEND_METRICS=false ${WRANGLER:-bunx wrangler@4} deploy --keep-vars
[ -z "${MOE_APPS:-}" ] || { cd views && WRANGLER_SEND_METRICS=false ${WRANGLER:-bunx wrangler@4} deploy --keep-vars; }

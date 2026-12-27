#!/bin/sh
# Sends the central server (central/) to the Railway service its folder is linked to, with the page of Moe that scripts/build-web-app.sh made.
#   sh scripts/central-deploy.sh [folder of the bundle]
set -eu
cd "$(dirname "$0")/.."
bundle="${1:-target/web-app/bundle}"
[ -f "$bundle/manifest.json" ] || { echo "no bundle at $bundle: run scripts/build-web-app.sh first" >&2; exit 1; }

to=$(mktemp -d "${TMPDIR:-/tmp}/moe-central.XXXXXX")
trap 'rm -rf "$to"' EXIT
# What is committed, and only that: nothing that is on this computer and not in the repository goes along.
git archive HEAD:central | tar -x -C "$to"
# The bundle's folder keeps the files of older builds; its manifest names the ones of this. Their own check is their hash, which is in it.
python3 -I - "$bundle" "$to/web" <<'PY'
import hashlib, json, pathlib, shutil, sys
src, dst = map(pathlib.Path, sys.argv[1:])
for f in json.loads((src / "manifest.json").read_text())["files"]:
    name = pathlib.PurePosixPath(f["path"])
    assert not name.is_absolute() and ".." not in name.parts, name
    body = (src / name).read_bytes()
    assert hashlib.sha256(body).hexdigest() == f["sha256"], f"{name} is not the file of the manifest"
    (dst / name).parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src / name, dst / name)
    if f.get("br_sha256"):
        small = pathlib.Path(f"{src / name}.br")
        assert hashlib.sha256(small.read_bytes()).hexdigest() == f["br_sha256"], f"{small} is not the file of the manifest"
        shutil.copyfile(small, f"{dst / name}.br")
PY
# git ignores the page, and Railway would too.
sed -i.bak '/^\/web\/$/d' "$to/.gitignore" && rm "$to/.gitignore.bak"
du -sh "$to" | cut -f1
cd central
"${RAILWAY:-railway}" up "$to" --path-as-root --detach --message "$(git log -1 --format=%h)" </dev/null

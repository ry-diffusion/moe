/** What a page of ours asks the account server for, with the session of the person: the page of the account (`app.js`) and the app at /app use it. */

/** What the server, or the browser, refused. Its message is one word, which each of the two says in its own way. */
export class No extends Error {}

export async function ask(method, path, body) {
  const file = body instanceof Blob;
  const said = await fetch(path, { method, body: file ? body : body && JSON.stringify(body), headers: file || !body ? {} : { "Content-Type": "application/json" } }).catch(() => {
    throw new No("net");
  });
  const is = await said.json().catch(() => ({}));
  if (!said.ok) throw new No(is.no ?? "broken");
  return is;
}

export const passkeys = !!window.PublicKeyCredential?.parseRequestOptionsFromJSON;

export async function finger(first, last, asked) {
  const options = await ask("POST", `/api/passkey/${first}`, asked ?? {});
  const make = first === "new";
  const publicKey = make ? PublicKeyCredential.parseCreationOptionsFromJSON(options) : PublicKeyCredential.parseRequestOptionsFromJSON(options);
  const answer = await navigator.credentials[make ? "create" : "get"]({ publicKey }).catch((e) => {
    throw new No(e.name === "NotAllowedError" ? "refused" : e.name === "InvalidStateError" ? "taken" : "passkey");
  });
  await ask("POST", `/api/passkey/${last}`, { answer: answer.toJSON() });
}

/** A square of 320 points, made here: the original never leaves the device, nor where it was taken. */
async function square(file) {
  const picture = await createImageBitmap(file).catch(() => {
    throw new No("photo");
  });
  const side = Math.min(picture.width, picture.height);
  const canvas = Object.assign(document.createElement("canvas"), { width: 320, height: 320 });
  canvas.getContext("2d").drawImage(picture, (picture.width - side) / 2, (picture.height - side) / 2, side, side, 0, 0, 320, 320);
  return new Promise((done) => canvas.toBlob(done, "image/jpeg", 0.9));
}

/** Asks for a picture and sends it there. False when none was chosen. */
export async function photo(path) {
  const input = Object.assign(document.createElement("input"), { type: "file", accept: "image/*" });
  const file = await new Promise((done) => {
    input.addEventListener("change", () => done(input.files[0]));
    input.addEventListener("cancel", () => done());
    input.click();
  });
  if (file) await ask("PUT", path, await square(file));
  return !!file;
}

/** The same for the app, which speaks in words (`moe-rune-web`, page.rs): JSON in and out, or the word of a refusal. */
export async function door(what, path, body) {
  if (what === "go") {
    // GitHub comes back to the page of the account, which leads here (`app.js`), and the app opens on what was being changed (`boot.js`).
    localStorage.toApp = Date.now();
    sessionStorage.opens = "account";
    location.assign(path);
    return new Promise(() => {});
  }
  if (what === "photo") return JSON.stringify(await photo(path));
  if (what === "finger") return JSON.stringify((await finger("new", "keep")) ?? {});
  return JSON.stringify(await ask(what, path, body ? JSON.parse(body) : undefined));
}

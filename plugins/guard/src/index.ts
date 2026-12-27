// Looks at what each turn changed and says, over the box of that conversation, when it took a shortcut: a test turned off, checks removed, a
// dependency nobody spoke of, too many files. It only reads git, and sends nothing until "Fix" is pressed.
// The idea is of gustavofvs (pull request 14, "Vibe Drift Guardian").
import { app, definePlugin, exec, i18n, log, ui, type Session } from "@moe/plugin-sdk";
import { news, parseDiff, type FileDiff, type Finding } from "./logic.ts";

const GIT = "/usr/bin/git";
/** Nothing of the repository's own configuration runs or changes the form of what is read. */
const SAFE = ["--no-optional-locks", "-c", "core.fsmonitor=false", "-c", "core.quotePath=false"];
const DIFF = ["-U0", "--no-color", "--no-ext-diff", "--no-textconv", "--src-prefix=a/", "--dst-prefix=b/"];
/** shortcut: of the files git does not know yet, the first ones only (a call for each); one call when git can diff them all at once. */
const UNKNOWN = 20;

/** The folder when the last turn ended, or when the agent connected. */
type Start = { head: string; at: string; open: FileDiff[] };
const starts = new Map<bigint, Start>();
const told = new Map<bigint, Finding[]>();

/** What git says, or nothing where it cannot: no repository, or a commit that is gone. */
function git(cwd: string, args: string[], ok = 0): string | undefined {
  const r = exec.run(GIT, [...SAFE, ...args], cwd);
  return r.code === ok ? r.stdout : undefined;
}

/** What is in the folder and in no commit. */
function uncommitted(cwd: string): string {
  const files = (git(cwd, ["ls-files", "--others", "--exclude-standard"]) ?? "").split("\n").filter(Boolean);
  // `--no-index` ends with 1 when there is a difference, as there is with a new file.
  const fresh = files.slice(0, UNKNOWN).map((f) => git(cwd, ["diff", "--no-index", ...DIFF, "--", "/dev/null", f], 1) ?? "");
  return [git(cwd, ["diff", ...DIFF, "HEAD"]) ?? "", ...fresh].join("\n");
}

function look(cwd: string): { start: Start; open: string } | undefined {
  const head = git(cwd, ["rev-parse", "HEAD"])?.trim();
  if (!head) return undefined;
  const open = uncommitted(cwd);
  return { start: { head, at: new Date().toISOString(), open: parseDiff(open) }, open };
}

function begin(s: Session) {
  const now = look(s.cwd);
  if (now) starts.set(s.id, now.start);
}

function end(s: Session) {
  const from = starts.get(s.id);
  const now = look(s.cwd);
  if (!now) return;
  starts.set(s.id, now.start);
  // The first turn it sees of a conversation has nothing to be compared with.
  if (!from) return;
  // Only the commits made here since: not what a merge or a pull brought.
  const range = [`--since=${from.at}`, "--first-parent", "--no-merges", "--format=", `${from.head}..HEAD`];
  const commits = from.head === now.start.head ? "" : (git(s.cwd, ["log", "-p", "--reverse", ...DIFF, ...range]) ?? "");
  const found = news(parseDiff(`${commits}\n${now.open}`), from.open);
  if (found.length > 0) log.info(`${s.title}: ${found.map((f) => `${f.kind} ${f.file}`).join(", ")}`);
  told.set(s.id, found);
  draw(s.id);
}

const says = (f: Finding) => i18n.t(f.kind, { file: f.file, what: f.what, n: f.n });

function draw(id: bigint) {
  const found = told.get(id) ?? [];
  const band = `session:${id}`;
  if (found.length === 0) {
    told.delete(id);
    ui.clearBand(band);
    return;
  }
  const more = found.length > 1 ? ` ${i18n.t("more", { n: found.length - 1 })}` : "";
  const buttons = [
    { label: i18n.t("fix"), action: "fix" },
    { label: i18n.t("dismiss"), action: "dismiss" },
  ];
  ui.band(band, { notice: { text: says(found[0]) + more, buttons } });
}

export default definePlugin({
  sessionStart: begin,
  turnEnd: ({ session }) => end(session),
  langChanged: () => {
    for (const id of told.keys()) draw(id);
  },
  action({ action, session }) {
    if (!session) return;
    const found = told.get(session.id);
    // Sent first: when that is refused, the notice stays.
    if (action === "fix" && found) app.send(session.id, [i18n.t("ask"), ...found.map((f) => `- ${says(f)}`), i18n.t("ask-end")].join("\n"));
    told.delete(session.id);
    draw(session.id);
  },
});

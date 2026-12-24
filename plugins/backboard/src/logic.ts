// Pure rules of the Backboard sync (no host calls), so they can be tested with plain node.

/** Backboard status for each Moe kanban lane. */
export const STATUS: Record<string, string> = { inbox: "inbox", building: "now", validating: "now", needs_you: "waiting", ready: "now", done: "done" };

/** Optional ~/Library/Application Support/Moe/backboard.json: Backboard boards and the projects each one accepts. */
export interface Config {
  /** Board for projects no entry lists. */
  defaultBoard?: string;
  /** Board name → project names it accepts, e.g. { "work": ["Api", "Web"] }. */
  boards?: Record<string, string[]>;
}

export const DEFAULT_BOARD = "personal";

/** The board and Backboard project name for a Moe project: a listed project keeps the listed spelling. */
export function route(project: string, cfg: Config | undefined): { board: string; label: string; listed: boolean } {
  for (const [board, names] of Object.entries(cfg?.boards ?? {})) {
    const hit = names.find((n) => n.toLowerCase() === project.toLowerCase());
    if (hit) return { board, label: hit, listed: true };
  }
  return { board: cfg?.defaultBoard ?? DEFAULT_BOARD, label: project.charAt(0).toUpperCase() + project.slice(1), listed: false };
}

/** Backboard's convention: a short title, at most 70 characters. */
export const fitTitle = (t: string): string => {
  const s = t.trim().replace(/\s+/g, " ");
  return s.length <= 70 ? s : `${s.slice(0, 69).trimEnd()}…`;
};

export const sameProject = (a: string | undefined, b: string): boolean => (a ?? "").toLowerCase() === b.toLowerCase();

/** "backboard:42" → 42. */
export const taskId = (externalId: string | null | undefined): number | undefined => {
  const m = /^backboard:(\d+)$/.exec(externalId ?? "");
  return m ? Number(m[1]) : undefined;
};

/** The id in add_task's reply ("added task 42 ..."). */
export const addedId = (out: string): number | undefined => {
  const m = /^added task (\d+)/.exec(out);
  return m ? Number(m[1]) : undefined;
};

/** "<repo>:moe/MOE-N", or "moe/card-N" before the card codes: the branch of a Moe worker (Session.branch, a task's branch). */
export const isWorkerBranch = (branch: string | null | undefined): boolean => /:moe\/(card|[A-Z]{2,5})-\d+$/.test(branch ?? "");

// Combining marks by range: the plugin's JS engine has no \p{M} regex escapes (the build fails).
// shortcut: the plugin's JS engine has no String.prototype.normalize either, so there accents still count; fine while titles come from the same writers.
const normTitle = (t: string): string => {
  const s = fitTitle(t);
  return (typeof s.normalize === "function" ? s.normalize("NFD") : s).replace(/[\u0300-\u036f]/g, "").toLowerCase();
};

export interface BackboardTask {
  id: number;
  title: string;
  project?: string;
  urgent?: boolean;
  note?: string;
  source?: string;
  branch?: string | null;
  session?: string | null;
}

/** A Backboard task becomes a card only when it is new work: not linked to a card, not made by a
 * Moe worker for its own card (ADR 0007), and not the title of a card still open in that project. */
export function importable(t: BackboardTask, project: string, cards: { title: string; lane: string; externalId?: string | null }[], workerSessions: Set<string>): boolean {
  if (!sameProject(t.project, project) || cards.some((c) => c.externalId === `backboard:${t.id}`)) return false;
  if (isWorkerBranch(t.branch) || (!!t.session && workerSessions.has(t.session))) return false;
  const title = normTitle(t.title);
  return !cards.some((c) => c.lane !== "done" && normTitle(c.title) === title);
}

/** Seconds between two stats pushes of the same task from turn ends. */
export const STATS_EVERY = 60;

/** What Backboard learns about a card's real work: active agent minutes (rounded up, so a short run is not 0) and tokens. */
export function workStats(c: { agentSecs?: bigint | number; spentTokens?: bigint | number }): { agent_minutes: number; tokens: number } {
  return { agent_minutes: Math.ceil(Number(c.agentSecs ?? 0) / 60), tokens: Number(c.spentTokens ?? 0) };
}

/** Per-task record of the last stats sent: at most one push a minute, and none when nothing changed. */
export class StatsGate {
  private last = new Map<number, { at: number; key: string }>();
  private every: number;
  constructor(every = STATS_EVERY) {
    this.every = every;
  }
  /** True when the stats should go now. `force` (a lane move) skips the clock but still skips identical stats. */
  due(id: number, stats: { agent_minutes: number; tokens: number }, now: number, force = false): boolean {
    const prev = this.last.get(id);
    if (stats.agent_minutes === 0 && stats.tokens === 0) return false;
    if (!prev) return true;
    if (prev.key === JSON.stringify(stats)) return false;
    return force || now - prev.at >= this.every;
  }
  sent(id: number, stats: { agent_minutes: number; tokens: number }, now: number) {
    this.last.set(id, { at: now, key: JSON.stringify(stats) });
  }
}

/** An older Backboard rejects the stats fields it does not know. */
export const isUnknownField = (msg: string): boolean => /(agent_minutes|tokens)/.test(msg) && /(unknown|unexpected|unrecognized|invalid|additional|not allowed|not supported)/i.test(msg);

/** Backboard's reply for a task that was deleted there: "task 42 not found". */
export const isTaskNotFound = (msg: string): boolean => /task \d+ not found/i.test(msg);

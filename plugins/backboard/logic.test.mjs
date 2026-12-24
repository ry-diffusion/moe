// Run: node --test plugins/backboard
import assert from "node:assert/strict";
import { test } from "node:test";
import { STATUS, addedId, fitTitle, importable, isWorkerBranch, route, taskId } from "./src/logic.ts";

test("lanes map to Backboard statuses", () => {
  assert.deepEqual(["inbox", "building", "validating", "needs_you", "ready", "done"].map((l) => STATUS[l]), ["inbox", "now", "now", "waiting", "now", "done"]);
});

test("titles fit in 70 characters", () => {
  assert.equal(fitTitle("  Corrigir   login "), "Corrigir login");
  const long = fitTitle("x".repeat(100));
  assert.equal(long.length, 70);
  assert.ok(long.endsWith("…"));
});

test("project names follow the board", () => {
  const cfg = { boards: { work: ["Api", "Web"] }, defaultBoard: "home" };
  assert.deepEqual(route("api", cfg), { board: "work", label: "Api", listed: true });
  assert.deepEqual(route("moe", cfg), { board: "home", label: "Moe", listed: false });
  assert.deepEqual(route("api", undefined), { board: "personal", label: "Api", listed: false });
});

test("external ids round trip", () => {
  assert.equal(taskId("backboard:42"), 42);
  assert.equal(taskId("linear:42"), undefined);
  assert.equal(taskId(null), undefined);
  assert.equal(addedId("added task 7 on pessoal"), 7);
});

test("only new work is imported: no worker tasks, no titles of open cards", () => {
  const cards = [
    { title: "Corrigir login", lane: "building", externalId: "backboard:1" },
    { title: "Exportar relatório", lane: "done", externalId: null },
  ];
  const workers = new Set(["acp-worker"]);
  const task = (over) => ({ id: 9, title: "Nova tela", project: "Moe", ...over });
  assert.ok(importable(task({}), "moe", cards, workers));
  assert.ok(!importable(task({ project: "Pack" }), "moe", cards, workers), "other project");
  assert.ok(!importable(task({ id: 1 }), "moe", cards, workers), "already linked");
  assert.ok(!importable(task({ branch: "card-26:moe/card-26" }), "moe", cards, workers), "worker branch");
  assert.ok(!importable(task({ branch: "/Users/x/git/app.web:moe/card-14" }), "moe", cards, workers), "worker branch with a path");
  assert.ok(!importable(task({ session: "acp-worker" }), "moe", cards, workers), "worker session");
  assert.ok(importable(task({ session: "acp-chat", branch: "moe:main" }), "moe", cards, workers));
  assert.ok(!importable(task({ title: "  corrigir   LOGIN " }), "moe", cards, workers), "same title as an open card");
  assert.ok(importable(task({ title: "Exportar relatório" }), "moe", cards, workers), "a done card does not block");
  assert.ok(isWorkerBranch("moe:moe/card-2") && isWorkerBranch("moe:moe/ZED-2") && !isWorkerBranch("moe:moe/zed-2") && !isWorkerBranch("moe:moe/card-x") && !isWorkerBranch(null));
});

test("importable works in the plugin engine, which has no String.prototype.normalize", () => {
  const saved = String.prototype.normalize;
  delete String.prototype.normalize;
  try {
    const cards = [{ title: "Corrigir login", lane: "building", externalId: null }];
    assert.ok(!importable({ id: 9, title: "corrigir LOGIN", project: "Moe" }, "moe", cards, new Set()));
    assert.ok(importable({ id: 9, title: "Nova tela", project: "Moe" }, "moe", cards, new Set()));
  } finally {
    String.prototype.normalize = saved;
  }
});

import { StatsGate, isTaskNotFound, isUnknownField, workStats } from "./src/logic.ts";

test("workStats rounds agent seconds up to minutes and passes tokens", () => {
  assert.deepEqual(workStats({ agentSecs: 0n, spentTokens: 0n }), { agent_minutes: 0, tokens: 0 });
  assert.deepEqual(workStats({ agentSecs: 1n, spentTokens: 1200n }), { agent_minutes: 1, tokens: 1200 });
  assert.deepEqual(workStats({ agentSecs: 125, spentTokens: 5 }), { agent_minutes: 3, tokens: 5 });
  assert.deepEqual(workStats({}), { agent_minutes: 0, tokens: 0 });
});

test("StatsGate sends once a minute per task, never identical or empty stats", () => {
  const g = new StatsGate(60);
  const a = { agent_minutes: 1, tokens: 10 };
  const b = { agent_minutes: 2, tokens: 20 };
  assert.equal(g.due(1, { agent_minutes: 0, tokens: 0 }, 0), false, "nothing to report");
  assert.equal(g.due(1, a, 100), true);
  g.sent(1, a, 100);
  assert.equal(g.due(1, a, 400), false, "same stats");
  assert.equal(g.due(1, b, 130), false, "inside the minute");
  assert.equal(g.due(1, b, 160), true, "a minute later");
  assert.equal(g.due(1, b, 130, true), true, "a lane move skips the clock");
  g.sent(1, b, 160);
  assert.equal(g.due(1, b, 130, true), false, "but not identical stats");
  assert.equal(g.due(2, a, 101), true, "another task has its own clock");
});

test("older Backboard errors are told apart from a deleted task", () => {
  assert.equal(isUnknownField("unknown field agent_minutes"), true);
  assert.equal(isUnknownField("Unexpected argument: tokens"), true);
  assert.equal(isUnknownField("task 4 not found"), false);
  assert.equal(isUnknownField("'now' is full"), false);
  assert.equal(isTaskNotFound("task 42 not found"), true);
  assert.equal(isTaskNotFound("Error: Task 7 not found"), true);
  assert.equal(isTaskNotFound("unknown field tokens"), false);
});

# One signature setting for every engine Moe starts, default none

Status: accepted
Date: 2026-12-11
Card: #496

## Context

Agents add a signature to the commits and pull requests they write: Claude Code a `Co-Authored-By` trailer and a "Generated with" footer, Codex its own trailer and footer. Moe's lean Claude agents (ADR 0037) skip the user's `settings.json` (`--setting-sources project,local`), so turning the signature off there never reached them: 195 of the last 300 develop commits carried a Claude trailer. Commit 6d152d1 fixed that with a fixed `--settings` value. The user then asked for one place, in Moe, to manage it for every engine.

## Decision

1. **One setting, Settings (⌘,) → Agents → "Signature in commits and PRs"**, with three options: None (the default), Agent default, and Custom text (one line for the commit trailer, one for the PR footer). It is global, with an optional override per project (follow the global one, or any of the three).
2. **None is the default for every engine.** Moe's commits are the user's own; a signature is something the user opts into. A host that sends no value (an older host, the bench) also means None, never the agent's own signature.
3. **The Host owns the value** (ADR 0053): `moe_host::attribution` reads and writes the keys `attribution`, `attribution_commit` and `attribution_pr` (global) and the same three as per-project picks. The connect step (`app/connect.rs`, the one door for chat, workers, reviewers, council and coordinator sessions) puts the effective value in `_meta.moe.attribution`; the adapter reads it into `Choice.attribution`. The type is `moe_acp::Attribution`. A typed protocol command for it waits for #491; the settings window writes through the Host like the notices switch does.
4. **Each engine gets the value through its own control, and only where one exists:**
   - Claude Code: `--settings` as a flag setting, so lean agents honour it. None passes empty `attribution.commit`/`pr` and `includeCoAuthoredBy: false`; Custom passes the two texts; Agent default passes nothing.
   - Codex: no control. It adds its trailer from a workspace policy (`commit_attribution_enabled`) delivered by the ChatGPT account, with no flag or `config.toml` key (checked on codex-cli 0.175.0; `-c` overrides have no effect). Moe passes nothing.
   - Antigravity: no control. Its CLI has no signature text and no setting for one (checked on the installed `agy`).
   - The settings page says so ("only Claude Code obeys this setting"), and `engine_honours` is the single place that records it, so the UI cannot promise more than the engines do.

## Options considered

Keep a fixed "no attribution" constant: rejected, the user wants to change it from the UI. Inject a "do not add a trailer" developer instruction into Codex: rejected, Codex's own policy text tells the model to ignore earlier instructions that disable attribution, so it would be unreliable and a prompt hack on a feature we cannot see. Per-project custom texts: rejected as extra surface; a project on Custom text uses the global texts.

## Consequences

New agents start without a signature unless the user chooses otherwise, which changes what users of Claude Code see compared with before 6d152d1 only if they had never turned it off. Codex commits can still carry its trailer, and the page says so. If Codex or Antigravity add a control, `engine_honours` and the adapter's args are the two places to change.

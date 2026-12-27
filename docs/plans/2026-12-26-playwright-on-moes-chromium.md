# `moe browser`: the project's Playwright on Moe's browser

Proof and plan. Nothing was changed in the repository. One Mac, arm64, 2026-12-26. Playwright 1.66.1 (and 1.53.2), CEF 158.0.7 (Chromium 158.0.8127.108), Chrome for Testing builds 158.0.8127.107 (.108 is not published). All runs headless.

## What was proved

- Playwright starts Chromium with `--remote-debugging-pipe` (CDP on fds 3 and 4), a new `--user-data-dir`, `--no-startup-window`, `--no-sandbox`, `--headless` and some 40 quiet switches. First calls: `Browser.getVersion`, `Target.setAutoAttach`, `Target.createBrowserContext`, `Browser.setDownloadBehavior`, `Target.createTarget`, then `Page`, `Emulation`, `Storage`.
- **CEF 158 takes the pipe and answers those.** No port. With `--headless` no window showed. Without it a real 1200x821 window opened.
- **Unchanged, it does not work**: `newPage` fails. CEF announces a new tab as type `other` (it says `page` a moment later) and Playwright drops it.
- Two ways round, neither touches the project: the variable `PW_CHROMIUM_ATTACH_TO_OTHER=1` (internal; video then stays off), or a small relay on the pipe that renames the type (30 lines; video works).
- The relay also has to open the first page for `launchPersistentContext`.
- The engine removes `--no-sandbox`; GPU, network, storage and renderer processes are sandboxed.
- No connection outside loopback after 45 s idle, CEF or headless shell.

## Table (48 tests)

goto, roles and text, fill, keys, mouse, pages, popups, contexts, route, request, dialogs, download, upload, frames, screenshots, aria snapshot, PDF, video, trace, mobile, locale, geolocation, storage state, offline, clock, service worker, 4 workers.

| Browser | Pass | What fails |
|---|---|---|
| Playwright's own headless shell 161 | 48 | |
| chrome-headless-shell 158 | 48 | |
| Chrome for Testing 158 (full) | 47 | one picture compare against the headless shell's picture (1% of pixels) |
| CEF 158, unchanged | fails | every test that needs a page |
| CEF 158, variable only | 46 | PDF, video |
| CEF 158, relay | 47 | PDF (`Page.printToPDF` does not exist) |
| Playwright 1.53 + headless shell 158 | 48 | |
| Playwright 1.53 + CEF relay | 46 | PDF, one picture compare |

Also on CEF: `playwright screenshot` timed out in 2 of 11 runs (not explained).

| | headless shell 158 | Chrome for Testing 158 | CEF 158 (relay) |
|---|---|---|---|
| Download | 105 MB (Linux x64 132 MB) | 200 MB | 141 MB |
| On disk | 205 MB | 377 MB | 342 MB |
| Start to first picture, first / warm | 0.56 / 0.23 s | 1.4 / 0.9 s | 1.5 / 0.9 s |
| Memory, 1 / 3 pages | 95 / 171 MB | 300 / 381 MB | 674 / 661 MB |
| 30 new contexts | 2.9 s | not measured | 10.6 s |
| This suite, warm, 4 workers | 7 s | 22 s | 26 s |

## Recommended way

**The same Chromium as Moe's engine, in its usual form.** `chrome-headless-shell` for tests; Chrome for Testing downloaded only when someone asks for a window (`--headed`, `codegen`, `open`, `--ui`). This is the 1:1 way: it is what Playwright itself runs, only at Moe's version. Playwright 1.65 pins this same major (158).

CEF is close but not 1:1: no PDF, a relay that depends on a detail of CEF, 4 to 7 times the memory, much slower contexts. And it would not buy the view: pages Playwright makes are CEF's own tabs, not the off-screen pages Moe draws. Keep CEF for what the person and agents look at. ADR 0194 needs one line: tests run on the same Chromium, not the same program.

Screenshot baselines depend on version and form. Here 158 matched 161, which is luck, not a promise. `--own-browser` should run the project's pinned build.

## The command

- `moe browser <anything>` runs `node <project's playwright/cli.js> <anything>`, arguments untouched. Found from the current folder up, so npm, pnpm, yarn classic and bun work; Yarn PnP goes through `yarn exec`. It never installs a package. **Not tried: pnpm, yarn, bun.**
- The browser is set with `PLAYWRIGHT_BROWSERS_PATH`: a folder Moe writes for the project's `browsers.json` revisions, with one-line scripts that start Moe's build. Both layouts (before and after Playwright 1.57). `firefox`, `webkit` and `ffmpeg` in it link to the real ones (video needs `ffmpeg`). There is no variable for the executable path.
- `install` and `uninstall` pass through without the override.
- Not covered, and said when seen: `channel: 'chrome'` or `'msedge'`, and `executablePath` in the project's config.
- No Playwright: `This folder has no Playwright. Add it with: npm i -D @playwright/test` and exit 1.
- CI: the same command in `moe-daemon`. Headless shell exists for linux64 and linux-arm64 at 158.0.8127.107. System libraries stay the CI's job (`playwright install-deps`). Not tried on Linux.
- Google publishes MD5 only: compute SHA-256 once and write it in Moe's source, as for CEF. mac-arm64 shell: `9ab7c86e4bee7ad5d0d6ae4eb7f23ebf82392cb404ed1e92664095bd152265e7`; Chrome: `e4d6b2ed13ff288fc7500bb6e7398a20c173e74457f8514c0fb930811952f300`.

## The View

Proved with `scripts/moe-reporter.js`.

- Added with `PW_TEST_REPORTER`, which keeps the project's reporters (`--reporter` would replace them). The variable is internal to Playwright.
- `--trace=on` (unless the person gave `--trace`). It overrides the config's trace choice.
- One View per test: title, status, steps, and for each step the last trace frame before it ended. In the trial 19 of 21 steps had a picture (the first two have no page yet). Text of `fill` steps is hidden by title; pictures still show the screen.
- **Live frames need no CDP and no screencast of ours**: Playwright writes them while the test runs, in `test-results/.playwright-artifacts-*/traces/screencast/*.jpeg`. Moe watches the folder. Seen mid-run on 1.66; older layouts not checked.
- The View says "the run", with the commit.

## Security

- Who can start it: whoever can run a command in the project. It adds no socket and no port; CDP is on inherited descriptors only.
- Profile: Playwright's temporary one, removed after. Never the person's.
- Network: open for the person's own tests.
- **Proposed rule for agents (ADR 0190):** when the Host proves the caller is an agent, the browser starts with the three switches of the engine (resolver rules, dead proxy, no WebRTC outside) and the start script drops `proxyServer` from `Target.createBrowserContext`. Tried: the switches block a public name, **and a test's own `proxy` option gets past them**, so the second part is needed. A flag or a variable cannot lift the rule; the person can, per project.
- **This is not a wall.** The test code is Node with the agent's full network (`request`, `route.fetch`, plain `fetch`), and the agent can run `npx playwright` itself. The rule keeps browser pages local; Moe must not claim more. Not built.

## Steps

1. `moe browser`: find Playwright, download and check the headless shell, write the registry folder, pass through, errors. Test: a project like the proof's passes. **Useful alone.**
2. Done (MOE-1318, MOE-1351): the reporter. A run of `run_task` names a folder in `MOE_VIEWS`, `moe browser test` leaves a View of each test there, and the Host keeps them by project when the run ends, here or on another machine. The View says Moe ran it and on which commit; a later run of the same test takes its place. A run outside of `run_task` leaves none. Found on the way: `--trace=on` makes a test that starts a trace of its own fail, so a project with `tracing.start(` gets steps without pictures.
3. Live frames.
4. The agent rule, with a test that a public address and a test's own proxy are both refused.
5. Headed: Chrome for Testing on first use.
6. `moe-daemon` on Linux.
7. Only if CEF itself is wanted: the relay in Rust, PDF, context speed.

## What would make us stop

- A current Playwright no longer works with the pinned Chromium (Moe's CI runs the proof suite on the newest release).
- The registry folder layout or `PW_TEST_REPORTER` goes away and nothing replaces it.
- Projects mostly use `channel: 'chrome'`, which this does not reach.

## Decisions for the person

- A second download (105 MB) beside CEF, or insist that tests run in CEF and accept the gaps?
- Browser at Moe's version (proposed) or at the project's pinned one by default?
- Is the agent rule worth it, given that it is not a wall?

## Not checked

Headed modes (`codegen`, `open`, `--ui`), `show-report`, Firefox and WebKit, `connect`/sharding, component tests, pnpm, yarn, bun, Linux, a signed and notarized build, long runs. The relay was tried only with this suite and the persistent-context check.

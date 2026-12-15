# How Claude Desktop shows images and agent activity (card #672)

Research for a later set of implementation cards. It describes behaviour and measures in our own words. Nothing from
the reference's code, styles, icons, images, fonts or texts is copied here.

## 0. Method and limits (read this first)

* **Source.** Every number and rule below is a "reference measure": behaviour and numbers taken from the reference
  app, written in our own words. Nothing is copied from it.
* **What was not done.** There are **no screenshots and no live measurements** behind this file. A number that is a
  design token is exact for the token; how a given row composes several tokens on screen was not measured. Items
  we could not establish are marked **not verified** and each has a card step that checks it on a real screen first.
* **Two surfaces.** The reference shows the same engine in two places: the *Chat* (a conversation) and *Code*
  (agent sessions). Moe's chat is closest to Code, but the tool-step wording and grouping rules were found in the
  Chat, so both are described and labelled.
* **The scale caveat.** Many sizes are written as "rem × a text-size knob". At knob 1 they are the values given
  here. A second theme block uses a ratio of 16/17; we did not establish which one a default window runs, so treat
  sizes as ±1 px until checked on screen.
* **Private data.** No keys, tokens, account data or user files are in this file.

## 1. Images

### 1.1 What each kind of image looks like

| Case | Behaviour |
|---|---|
| Image the user attaches in the composer | A tile in a row above the text box. A new tile enters with a short scale-up from 92% plus a 4 px rise over 0.18 s; removing one slides the others over with a view transition of the same length. File attachments use the same row but are pills, and they animate their width and height too. |
| Image inside the user's own message | Sits above the text, inside the user turn, which is capped at a medium container width (32 rem = 512 px) in Code, and at 85 % of the column for the bubble measure token. The bubble itself has a corner radius of the base radius + 4 px and 12 px vertical padding (the horizontal one is a "large" step that was not resolved to pixels). |
| Image the agent produces or shows (answer image, tool result) | A block that fills the column width, **at most 28 rem (448 px) tall**, content fitted with "contain" (never cropped), small corner radius (6 px), a 1 px outline ring instead of a coloured border, cursor is a zoom-in. A caption, when the item has one, sits under the picture. |
| Several images together | Not a wrapped grid: one horizontal strip that snaps each picture to the centre. Each picture is a full-height cell with the same 6 px radius and 1 px border, zoom-in cursor. The box a picture may fill is passed in as two size variables (slide width, slide height), so a landscape and a portrait image both fit without cropping. Pictures that carry transparency are drawn on a white backing. |
| Small inline image (a chip in a list or a tool row) | A 24 px tall box, at least 24 px and at most 44 px wide, radius 4 px, 1 px border. |
| Loading or broken image | A neutral box 160 px tall by 240 px wide with a small secondary-text caption; a failed picture reports an error to the parent and is replaced by this state. |
| Thumbnail → large view | One click on any of the above opens a lightbox. Backdrop fades in over 0.2 s; the picture scales in over 0.25 s (ease-out). A caption and the action buttons of the large view were **not verified** (not observed). |
| Hover on a thumbnail | **Not verified.** Only the zoom-in cursor and a focus ring were found; no hover preview was seen. |

### 1.2 Things Claude does that Moe does not (yet)

* Images are sized by *the column*, not by a fixed pixel cap: they stretch to the column width up to 448 px of height.
* The ring (1 px outline) replaces a border, so a transparent PNG does not show a frame around empty pixels.
* A strip for several images that snaps, instead of a wrapping row.
* Pictures never load as a layout jump: the box keeps the image's aspect ratio (the ratio is passed
  as a style) while the bytes arrive.

## 2. Activity: what the chat shows the agent doing

### 2.1 Rules (Chat; the same wording families are used in Code)

1. **One verb pair per kind of work.** Each kind has a "doing" form (shown while it runs) and a "did" form (shown
   once done): run a command, read a file, edit a file, create a file, search the web, read a page, search past chats,
   search project files, share files, read or write memory, run code, load tools, use an integration. A count
   changes the wording ("a command" vs "N commands").
2. **A group of consecutive steps becomes one summary line.** The summary counts each kind, then:
   * sorts the kinds by count, largest first; the generic "used an integration" bucket loses ties;
   * shows up to **three** kinds; when there are more than three it shows **two** and ends with "and N more steps";
   * joins them with commas (a different separator in Japanese and Chinese) and writes the later ones in lower case;
   * counts file work by *distinct files*, not by calls: editing one file five times reads as one file edited, and
     integration calls count distinct servers;
   * a failure is a separate short tail ("N failed"), not a different kind of line.
3. **Thinking.** While it streams the label is the "doing" form of thinking. Once settled the label becomes the
   total time spent thinking (summed over the thought blocks); with no timestamps it falls back to a generic
   "thought process" label. Thinking is its own row, not merged into the tool summary.
4. **Open and closed.** Rows are collapsed by default; the header shows the summary and a chevron; opening
   shows the individual steps. Old rows in a long Code transcript fold themselves as you scroll away (the
   transcript signals the fold, and it re-folds on return), keeping the list light.
5. **Subagents and background work** get their own summary lines with counts per state: running, completed, failed,
   stopped (for commands and for subagents), "N subagents sent updates", "N tool calls", and a line for a hook
   that runs. A subagent's own steps live inside its row.
6. **Files changed** show as "created / changed / edited N files" with a diff when opened; many edits in one file
   collapse to "and N more edits in this file".
7. **Approval.** A tool that needs permission renders as a card docked above the composer (not in the flow of the
   transcript), with a per-tool layout: a command shows the command and its description; a file tool shows the path and
   a diff; search tools show the pattern; Agent and Task show their description; others show their arguments as
   formatted data. The body of such a card scrolls and is capped near **240 px** (238 px in the approval card),
   with a soft fade at the scroll edge. Questions from the agent use a sibling card with the same docking rule.
8. **Plan / to-do.** The agent's to-do list is a rail beside the work; while the list is being built the rail has
   a moving soft band (1.6 s, ease-in-out, 75 % opacity) and a decaying reveal when items finish.

### 2.2 States and motion

| State | What the user sees |
|---|---|
| Running | The label shimmers: a bright band sweeps the text, 3 s, linear, repeating, resting 15 % at each end, with an ease curve inside the sweep. A small "working" dot may pulse with a halo (2.5 s ease-in-out). In Code, a text-glyph spinner steps (not rotates) through a vertical stack of glyphs in 1.2 s. |
| Done | The label turns to the "did" form, quiet secondary colour; a check mark draws itself with a 0.18 s clip reveal in Code. |
| Failed | Still the same row; a short failure count in the danger colour; the detail is in the opened body. |
| New row arrives | Assistant text and rows rise 10 px with a spring over about 1.1 s; the user's bubble pops in from 92 % scale with a 6 px rise over 0.45 s and an overshoot curve. |
| Tool panel switching | Slides 8 px in or out over 0.14 s. |
| Open / close | A height animation through grid rows from 0 fr; reduced-motion removes it. |

Time labels were **not verified** on screen: the summary has a time form (see rule 3) but the threshold for showing it
was not found.

### 2.3 How text and activity interleave

The transcript is one column of rows separated by a gap that equals **half the line height of the text** (about
10.5 px with the answer font, 10 px with body; a 13 px fallback exists). The assistant's text indents by a variable
so faces or marks can sit to its left. The agent's prose and its step rows alternate in arrival order: text, a
collapsed activity line, text again. A permission or question card is the exception: it is pinned to the dock above
the composer and the in-flow copy is ordered last.

## 3. The measures that matter

All values are design units at text-size knob 1 (see section 0).

### 3.1 Column and spacing

| Measure | Value |
|---|---|
| Code transcript column | up to **48 rem = 768 px** (the width is a variable the page can change), side padding at least 20 px and growing with the composer's corner radius |
| Chat column (claude.ai chat) | content up to **960 px**, 1280 px in the wide layout, plus a side gutter of 32 px each side |
| User turn / bubble | max 512 px in Code, 85 % of the column for the bubble |
| Row gap | half a line: 10 to 10.5 px |
| Gaps | xs 8, sm 12, md 16, lg 28, xl 40 px |
| Paddings | xs 6, sm 8, md 12 px (lg and xl follow the container) |
| Composer radius | 14 px; cards use the base radius + 4 px; small radii 4 / 6 / 8 / 12 px |
| Image cap | 448 px tall; tool/approval bodies about 240 px |
| Docked region | The scroll area keeps top and bottom fade strips (the top one 32 px) over a transcript surface colour. |

### 3.2 Type

| Role | Size / line |
|---|---|
| Answer prose | 15 px / 21 px |
| Body (rows, labels, composer) | 14 px / 20 px |
| Footnote | 13 px / 17 px |
| Code | 13 px / 19 px |
| Caption | 12 px / 17 px |
| Heading | 15 px / 20 px |
| Title / page title / display | 22 / 28, 24 / 32, 28 / 36 px |

Fonts are a sans UI face, a serif for the assistant's response (a style setting that can be
switched to the sans or a dyslexia-friendly face) and a mono face. Moe does not need to match the faces.

### 3.3 Colour, relative to the surface

Neutral grey scale from 0 (white) to 900 (near black); the roles below point into it.

| Role | Light | Dark |
|---|---|---|
| Page / surface 0 | grey 20 | grey 900 |
| Surface 1 (transcript) | grey 10 (or white in the plain theme) | grey 850 |
| Surface 2 / 3 / popover | white | grey 830 / 800 / 800 |
| Text primary | black at 90 % | grey 50 |
| Text secondary | black at 60 % | grey 200 |
| Text muted / placeholder | black at 60 % / 54 % | grey 400 |
| Hairline border | ink at 12 %; muted hairline 10 % | same recipe, ink is light |
| Hover fill / selected fill | ink at 5 % / 10 % | same |
| Alpha steps for quiet fills | ink at 5 / 10 / 20 % | same |
| Status text | success, warning, danger, accent are role colours, one tone lighter in dark | |

Grey steps by number: 10 `#fcfcfc`, 20 `#f9f9f9`, 50 `#efefef`, 200 `#c2c2c2`, 400 `#878787`, 800 `#202020`,
830 `#1a1a1a`, 850 `#151515`, 900 `#0b0b0b`.

### 3.4 Motion tokens

Durations: fast 60 ms, snap 120 ms, base 200 ms, sheet 300 ms, slow 450 ms. Curves: a snap curve
(0.32, 0.72, 0, 1) for reveals, an overshoot curve (0.34, 1.3, 0.64, 1) for arrivals, ease-out for fades.
Everything above is switched off by the reduce-motion setting (the reduce-motion setting).

## 4. Moe today × Claude Desktop

Moe's numbers are design units from `crates/moe-ui/src/scale.rs`; the workspace zoom `ZOOM = 1.2`
(`crates/moe-ui/src/theme.rs`) multiplies them on screen. Moe's palette is warm brown (`theme.rs`, `Pal::new`);
Claude's is neutral grey. We keep our identity and only compare geometry and behaviour.

### 4.1 Images

| Point | Moe today (file) | Claude Desktop | Gap |
|---|---|---|---|
| Agent image | `Ui::thumb` in `iobox.rs`, called with `max = 360` from `items.rs` (Agent item); box hugs the picture, 1 px border, radius `RAD_MD` (10), pointer cursor | column wide, ≤ 448 px tall, 1 px ring, radius 6, zoom-in | Bigger cap, ring, cursor |
| Image in tool output | `tools.rs` body: `thumb(…, 320)` in a flex-wrap row inside a bordered card | same component as the agent image | Same fix as above |
| Image in the user's message | `Ui::user_bubble` (`items.rs`): `thumb(…, 200)`, right-aligned wrapping row, 8 px gap, above the bubble | inside the user turn, capped at 512 px / 85 % | Cap, strip behaviour |
| Several images | wrapping row (`flex_wrap`) | one snapping strip | Replace the layout |
| Hover | a larger floating preview (`ImgPreview`, `artifacts.rs`) | none found | Keep or drop: product call (see card I-1) |
| Click → big view | `iobox::open_image_dialog` + `morph.rs` (a morph from the thumbnail), picture fits `560 px` tall, Open and Download | backdrop fade + scale-in; buttons not verified | Moe already animates well; keep the morph |
| Caption | none | under the picture when present | Add if the engine item carries one (not verified that it does) |
| Composer attachment | `Moe.attachments` (`crates/moe/src/app/send.rs`), drawn by `view/composer.rs` (old `impl Moe`) | tile with 0.18 s enter | Move to `moe_ui` (card C-2) |
| File chip | `moe_ui::file_chip` (already new) | pill with width/height transition | fine |
| Broken / loading | text fallback ("[Image]") in `thumb` when no texture; no placeholder box | 240 × 160 placeholder, error callback | Add a placeholder with the image's ratio |

### 4.2 Activities

| Point | Moe today (file) | Claude Desktop | Gap |
|---|---|---|---|
| Step label | `tools::tool_label`: quiet verb + subject in full ink; shimmer 3000 ms while live | verb pair per kind, shimmer 3 s linear | Match; Moe's wording set is smaller (no web/page/memory/past-chat kinds) |
| Group summary | `tools::steps_summary` + `moe_core::step_counts`: up to 3 parts, then "and N more actions", failure as "(N failed)" | up to 3 parts (2 + "and N more steps" when > 3), sorted by count, file work counted by distinct files | Check `step_counts` ordering and distinct-file counting |
| Live group | `Ui::steps` shows the current step shimmering; time shown past 60 s | same idea; time rule not verified | Verify time rule |
| Collapse | per-group disclosure, chevron, indent with a left hairline; `TranscriptView` Normal/Thinking/Verbose | collapsed by default, old rows fold themselves in long Code transcripts | Auto-fold on scroll is missing |
| Thinking | `Ui::thought` (`items.rs`): shimmering while streaming, disclosure afterwards | "thinking" → total thinking time | Time label after settle |
| Tool body | `Ui::tool`: Input (cut to 3 lines, max 160 px) + Output (max 400 px scroll) in bordered mono cards, expand dialog | cell body capped near 240 px with scroll fade | Cap and fade differ; dialog is a Moe extra worth keeping |
| Diffs | `diff_view` in the output card | "N files edited" caption; "and N more edits in this file" | Caption for edits |
| Subagents | `activity` (`name · n`) while running, "N steps" after; a nested step list max 240 px | running / completed / failed / stopped counts per kind, "sent updates" line | Add per-state counts for background work |
| Plan / to-do | `Ui::plan`: card with a progress ring-bar and rows (strike-through on done) | a rail with a moving band while building | Different shape; product call (card A-4) |
| Approval | `permission_card` → `crates/moe/src/view/ask.rs` (old `impl Moe`), shown in the flow | docked above the composer, body ≤ 240 px, per-tool layouts | Move to `moe_ui` and dock (card A-5) |
| Running / done / error marks | `status.rs` (`status_icon`, `Status`), failed in red with an icon | spinner glyph (step), check draws itself, failure count in the danger colour | Compare glyph and check animation |
| Arrival motion | `motion::STEP_IN` 220 ms, rise 6 px (`RISE_DISTANCE`) | 1.1 s spring, 10 px | Moe is calmer; consider matching the distance |

### 4.3 Measures

| Measure | Moe today | Claude Desktop |
|---|---|---|
| Column | `chat::COLUMN = 744` × zoom 1.2 ≈ 893 px (plus a gutter); group chats use the full width | Code 768 px; chat 960 px |
| User bubble | max 85 %, radius 10, padding 16 / 12, accent-tinted fill with a 20 % accent border | max 85 % / 512 px, radius base + 4, padding "large" across (not resolved to px) and 12 px down |
| Row spacing | `chat_row` top padding: 24 (first), 18 (after a user turn), 9 (otherwise), group chat 14 / 0 | half a line ≈ 10 to 10.5 px between all rows |
| Answer text | 14 px / 22 px (`TXT_BASE` / `LEAD_BASE`) | 15 px / 21 px prose |
| Step row text | 14 px / 20 px | 14 px / 20 px body |
| Code / mono | 13 px / 20 px | 13 px / 19 px |
| Radii | 6 / 10 / 14 | 4 / 6 / 8 / 12; composer 14 |
| Border recipe | ink at 15 % (`border`), 10 % (`line`) | ink at 12 % / 10 % |
| Hover / fill | ink at 6 % / 8 % | ink at 5 % / 10 % |

Moe's numbers sit within about 1 px or 2 pp of the reference except the column (wider), the row rhythm (Moe is
looser after a user turn) and the image cap. These three are the visible differences.

## 5. Migration: "everything in the new interface instead of the old"

**Reading of the request.** "New interface" is taken to mean the screens written as `impl Ui` in `crates/moe-ui`
(cards #613 → #662), and "old" the screens still written as `impl Moe` in `crates/moe`. If the user meant
something else (a redesign, a different look), the orchestrator should confirm before opening the cards below.
`MOE_SIDEBAR=classic` is the one place the code calls a layout "old" explicitly.

### 5.1 What already moved to the new interface

`moe_ui::items` (user bubble, agent answer, error, thought, steps, plan), `moe_ui::tools` (step rows, Moe cards),
`moe_ui::iobox` (input/output boxes, thumbnail, image dialog, tool dialog), `moe_ui::chat` (row list, footer,
queued bubble, find bar, `Ui::chat`), `moe_ui::group_view` (group chat, #662), `welcome`, `artifacts`, `design_chip`,
`file_chip`, `morph`, `avatar_stage`, `markdown`.

### 5.2 What still draws the old way (all `impl Moe` or `Render for` in `crates/moe`)

| Screen / piece | Files | Lines |
|---|---|---|
| Composer (text box, attachments row, model picker, mode picker, context ring, sleep band) | `view/composer.rs`, attachments in `app/send.rs` | 553 |
| Permission and question cards | `view/ask.rs`, `app/queue.rs` (`permission_card`) | 221 |
| Plugin bands and title bar chrome | `view/bands.rs`, `view/chrome.rs`, `view/progress_chip.rs` | 631 + 360 + 286 |
| Popovers (context, card, slow I/O) | `view/popovers.rs` | 554 |
| Inspector (context breakdown, connectors) | `view/inspector.rs` | 483 |
| Create screen | `view/create.rs` (#624) | 125 |
| Sidebar (all of it, with the `classic()` switch) | `view/sidebar*.rs`, `view/session_index.rs`, `view/card_badge.rs` | about 2 500 |
| The frame itself | `view/mod.rs` (`Render for Moe`) | 512 |
| Side panels | `panels/*` (changes, design, terminal, browser, tasks, taskmgr, plugin, layout) | about 5 300 |
| Board | `board_view.rs`, `board_plain.rs` | about 1 700 |
| Settings window, tray | `settings_*.rs`, `tray.rs` | several thousand |

`view/chat.rs`, `view/markdown.rs` and `view/reveal.rs` are thin leftovers that only delegate or carry tests.

### 5.3 Cards, in order

The order is: first the two things the user asked for (images, activities), then the screens that carry them, then
the rest. Every card lands expand → migrate → contract (the old path stays until the callers move), has a
characterization test before the move, and runs the repo's gates.

**A. Activities (all in `crates/moe-ui`, plus `moe-core` for counting)**

* **A-1 Group summary parity.** Scope: make `moe_core::step_counts` and `tools::steps_summary` follow rule 2.1.2 (count-sorted, 3 parts or 2 + "more", distinct-file counting for read/edit/create, failures as a tail). Files: `crates/moe-core` (`step_counts`), `moe-ui/src/tools.rs`, i18n strings. Test: table tests in `tools.rs` (`steps_summary_reads_like_claude` extended) and a `moe-core` test with edits to one file.
* **A-2 Thinking time and more kinds.** Scope: after settling, the thought row shows the total time; add verbs for search, page fetch, web search (kinds the engine already reports as `Tool.kind`). Files: `items.rs` (`thought`), `tools.rs` (`tool_label`), i18n. Test: unit test on the label chosen per kind and status; one headless render test per state (live, done, failed).
* **A-3 Open/closed rules.** Scope: auto-fold old rows of a long transcript, re-open on return; keep `TranscriptView`. Files: `items.rs::steps`, `chat.rs` (list sync). Test: a headless test with a 60-row transcript that scrolls away and back.
* **A-4 Plan / to-do shape.** Scope: product decision first (keep the progress card, or move to a quieter rail with the moving band while building). If it moves, only `Ui::plan`. Files: `items.rs`. Test: render test of 0, some and all steps done. **Gate: ask the user** (this is a visible product call).
* **A-5 Approval and question cards into `moe_ui`, docked.** Scope: move `view/ask.rs` and `app/queue.rs::permission_card` to `impl Ui` (`ShellActions::permission_card` already exists), dock above the composer, per-tool layouts, body ≤ 240 px with an edge fade. Files: `moe-ui/src/ask.rs` (new), `crates/moe/src/view/ask.rs`, `shell.rs`. Test: characterization of today's card first, then render tests per tool kind. Depends on C-1 for the dock position. **Done in card #682** (with #680): `moe-ui/src/ask.rs`, docked in the composer's dock, tool kinds command/edit/MCP/other.
* **A-6 Background work lines.** Scope: counts per state for background commands and subagents. Files: `tools.rs`, `items.rs`, `moe-core` read model. Test: unit tests per state.

**I. Images (all in `crates/moe-ui`)**

* **I-1 One image component.** Scope: replace `Ui::thumb` for transcript images with a column-wide block (cap 448 px tall, contain, 1 px ring, radius at the small step, zoom-in cursor), and decide the hover preview (keep or drop; product call, default: keep). Files: `iobox.rs::thumb`, `items.rs` (Agent and user images), `tools.rs` (tool images), `artifacts.rs`. Test: layout tests for a wide, a tall and a tiny image (`imagesize` fixtures are already in `iobox.rs` tests); a dark and a light render.
* **I-2 Strip for several images and placeholders.** Scope: one snapping strip, a placeholder box with the image's ratio while the texture loads or fails, caption slot. Files: `iobox.rs`, `items.rs`, `read_cache.rs`. Test: render tests for 1, 3 and 9 images and for a failed texture.
* **I-3 Large view polish.** Scope: keep the morph; add backdrop fade 0.2 s and scale 0.25 s if the morph is not used, verify Open/Download parity. First step: look at the lightbox on a real screen (not verified here). Files: `iobox.rs::open_image_dialog`, `morph.rs`. Test: the existing `image_morph_lands_on_the_painted_picture` plus a reduce-motion case.

**C. Composer and the screens that carry the above**

* **C-1 Composer into `moe_ui`.** Scope: text box, model picker, mode picker, context ring, sleep band as `impl Ui`; the dock for approval cards sits above it. Files: `view/composer.rs`, `moe-ui/src/composer.rs` (new), `app/send.rs`. Test: characterization of send, queue and shortcuts before the move; render tests in light and dark. **Done in card #680**: `moe-ui/src/composer.rs` and `context_ring.rs`; the dock above the box is `ComposerProps::dock` (A-5 fills it).
* **C-2 Attachments row.** Scope: composer attachments as tiles with the 0.18 s enter and a remove button; the same component draws images and file chips. Files: `moe-ui/src/composer.rs`, `file_chip.rs`, `app/send.rs`. Test: paste an image, attach a file, remove one; headless.
* **C-3 Plugin bands, title bar chrome, popovers.** Files: `view/bands.rs`, `view/chrome.rs`, `view/progress_chip.rs`, `view/popovers.rs`. Test: the existing band and popover tests move with them; a render test per state.
* **C-4 Inspector and Create screen.** Files: `view/inspector.rs`, `view/create.rs`. Test: render tests; the #624 plain-words test stays.

**S. The rest of the shell** (not needed for image and activity parity, so last)

* **S-1 Sidebar.** Move `view/sidebar*.rs` to `impl Ui`; drop the `MOE_SIDEBAR=classic` switch (contract step). Test: the #623 checklist in `docs/notes/sidebar-623.md`.
* **S-2 Frame.** `Render for Moe` in `view/mod.rs` composes only `Ui` screens. Test: the "each state draws in light and dark" test in `view/mod.rs`.
* **S-3 Panels, board, settings, tray.** One card per area (`panels/*`, `board_view.rs`, `settings_*.rs`, `tray.rs`), each with its own characterization test. These are large; the orchestrator can leave them as `impl Moe` for now if the goal is only the chat.
* **S-4 Contract.** Delete the thin leftovers (`view/chat.rs`, `view/markdown.rs`, `view/reveal.rs`, `view/file_chip.rs`) and the `ShellActions` methods with no caller.

**G. Geometry (one small card, after I-1 and A-1)**

* **G-1 Align the three visible measures.** Column (744 × zoom vs 768), row rhythm (half a line), answer line height (22 vs 21). Files: `chat.rs` (`COLUMN`, `chat_row` top paddings), `scale.rs`. Test: `crates/moe/tests/scale_642.rs` stays green; a headless test of the row gaps. **Gate: ask the user**, because it changes how every chat looks.

### 5.4 Questions for the orchestrator or user

1. Is "new interface" the `impl Ui` screens, as read above?
2. Keep Moe's warm palette (default: yes) and compare geometry only?
3. Plan card: keep the progress card or move to a rail (A-4)?
4. Hover preview on thumbnails: keep (Moe extra) or drop (I-1)?
5. Should S-3 (panels, board, settings, tray) be in scope, or is the chat enough for now?

## 6. A message sent while the turn runs (card #695, 2026-12-15)

Source: reference measures (behaviour only, in our words).

**Verified (behaviour, in our words)**

* A message written during a turn is handed to the agent process as a normal user message flagged "next": the agent reads it inside the running turn, at its next safe point (often next to a tool result), not after the turn. A "now" flavour exists that interrupts the turn instead.
* Until the agent confirms it, the app keeps the message in a pending state: sent-but-unconfirmed ids, plus a "held" list when an earlier steer is still waiting. While anything is pending the session counts as having unfinished input.
* The leave-pending signal is the agent echoing the message back (or the turn starting on it). Pending entries with no echo for a long time are reaped. So the message joins the conversation when the agent confirms it, not when the user pressed send.
* If the turn ends before the agent read it, the message is not lost: it is parked and sent as the start of the next turn.
* Pending messages can be cancelled and reordered by id (there are bridge calls to cancel one queued message and to reorder one over another), and a stop can drop unread ones. An "edit" is not a separate call; it is cancel plus writing again.

**Not verified (the drawing itself was not observed)**

* How the waiting message looks (faded, label, chip, position), and whether its actions are always visible or on hover.
* Whether the confirmed message appears as a bubble exactly at the point of the turn where it was read, and with what motion.
* Whether the edit action exists as a button.

**What Moe does with this (our reading)**

* The ordering rule is the verified part: waiting message, then, on the agent's confirmation, a user bubble placed at the end of the transcript at that moment, so the agent's later lines sit below it. Moe's host already appends it that way when the steer is accepted.
* Moe shows two waiting states: "joining the turn" (a steer was sent and waits for the agent's confirmation) and "queued" (the agent cannot join a turn, so it waits for the next one).

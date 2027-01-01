# Chat behaviour (card #734)

How a session's transcript (the Code tab) looks and behaves: rules and numbers, in our own words. The numbers are in design units
(`z()` multiplies a unit by 1.2 to get points) and live in `moe_ui::chat_look`, which the rows read, so this page and the code agree.

**Where the numbers come from.** The approved design frames "Chat", "Chat com pergunta" and "Leitura de imagem" of `design/moe.figcraft`,
and the measures already in `docs/design/reference-measures.md`. Nothing is copied from another product: no files, styles, icons,
images, fonts or texts. What was taken from a still frame and not yet watched moving is marked **unverified**: the timings below are
Moe's own motion tokens until a session is watched on screen.

## The column

| Rule | Number |
|---|---|
| Reading column | `COLUMN` 768 units, centred, with the window's gutter on each side |
| Space between rows | `ROW_GAP` 10.5 (half an answer line); 24 over the first row |
| Answer text | `TXT_BASE` 14 on a `LEAD_BASE` 21 line |
| Secondary lines (tools, thoughts, notices) | the same size, in the secondary text colour |

The composer is the last thing in the column and is always whole; the transcript scrolls above it.

## Your message

* A bubble at the **right** of the column, as wide as its text and at most `USER_MAX_W` 512 units (two thirds of the column). Surface
  colour of a card, no border, radius `RAD_LG` 14, padding 16 by 12.
* Pictures and files you attached sit above the bubble, right-aligned: a picture as a picture (one alone at its own proportions, several
  as one strip), a file as a chip with its name.
* **A long message is cut.** Its length is estimated without measuring: every line of the text counts as one line per 64 characters
  (`CHARS_PER_LINE`). Over 12 lines (`CUT_LINES` 9.5 plus `CUT_SLACK` 2.5, so the button never hides a line or two), the bubble shows
  the first 9.5 lines (`CUT_H` 199.5 units), the last two of them under a fade into the bubble's colour (`CUT_FADE` 42), and
  "Show more" under the text. Open, it shows everything and the button reads "Show less". The state is per message and is kept while
  the session is open.
* A message waiting in the queue is drawn whole, a little faded, as before.

## Actions of a message

* They exist **only while the pointer is over the message**: the date, then fork, rewind, retry, edit and copy, right-aligned under the
  bubble. Their row always keeps its height (24 units), so nothing moves when they come and go.
* The date is the hour ("14:05") for a message of today, else the day and the month's short name ("5 dez"), with the year when it is
  not this year.

## The answer

* No bubble and **no avatar or character** (ADR 0108): the text starts at the column's left edge, like the tool lines.
* Markdown keeps the rhythm of card #678: paragraphs half a line apart, lists indented, titles heavier, inline code on a quiet fill,
  code blocks in the mono font with a copy button.
* A bot's reply shows the bot's name as a small secondary label over its text, with no badge.
* **Streaming.** The answer is revealed at an even pace and its newest words fade in (card #621); the row grows downwards only, and the
  rows above it never move. Under "reduce motion" the text appears as it arrives. The pace is Moe's own: **unverified** against a
  watched session.

## Tool lines

* A run of tool calls is **one line** in the secondary colour: what was done, by kind, largest count first, at most three kinds (or
  two and "and N more steps"), failures as the last piece ("Ran 3 commands, read 2 files, 1 failed"), then an arrow.
* A kind of file work that touched **one** file names it instead of counting it, and the name is in the primary text colour:
  "Ran a command, read h.png". Several files are counted ("read 2 files").
* While the group is running, the line shows the step under way, shimmering.
* A click opens the group: the arrow turns down and the steps appear under the line, fading in and settling over `STEP_IN` (220 ms,
  ease-out; **unverified** as the reference's time). A second click folds it. In a long transcript, a group left open folds by itself
  when it is scrolled far away and is open again on return (card #677).
* **A short label** for a group ("Fixes the text, writes captions, rebuilds") is **not drawn yet**: no engine sends one with a group of
  tools today, so the counts are the line. A single tool keeps its own description as its line, as before.

### Pictures a tool read

* The pictures the tools of a group brought (a picture that was read, a screenshot) are **small thumbnails at the right edge of the
  column**, on the tool line: each as tall as the line (`THUMB_H` 21), with its own proportions up to `THUMB_MAX_W` 40 wide (cropped to
  fill), 4 units apart, radius 4. At most `THUMB_MAX` 4; the rest is "+N".
* A thumbnail's box has its size before the picture is decoded. The decode runs off the UI thread and the box is filled when it
  lands, so the line never moves.
* A click on a thumbnail opens the picture in the viewer (it does not fold or open the group).
* An open group hides the thumbnails: the picture is in the step's output, at its full size.

## Thinking

* One folded line: "Thought for 5s" and a one-line preview of the thought, in the secondary colour, with an arrow. While it streams, the
  line shimmers and shows the newest line of the thought. A click opens the whole of it under a thin rule, at most 260 units tall,
  scrolling inside.

## Scrolling

* The transcript **follows the end** while you are at the end: new rows and a growing answer keep the last line in view.
* Scrolling up **lets go**: the view stays where you put it while the answer keeps arriving, and a round button with a down arrow
  (32 units) appears centred over the composer, 12 units above it. A click, or scrolling back to the end, follows again and the button
  goes.
* Older pages load when the top is reached, and the row you were reading stays where it was.

## Errors and notices

* **An error** is inline: an icon and a headline in the error's tone, the message under it in secondary text, retry and copy at the
  right. No box.
* **A message Moe wrote to the agent** ("Since the last notice…", a card's brief) is one secondary line with an icon and an arrow; a
  click opens its text under a thin rule. A card that moved keeps its own small row.
* **The agent's notice over the composer** ("Heads up…") is one secondary line with an icon, cut at the column's edge, and an arrow; a
  click opens the whole notice, with its buttons, under a thin rule (at most 11 lines, scrolling inside). No box.
* **The plugins' status band** (chips, numbers, buttons) is not in the transcript column any more: it is taken apart, in the composer's
  chin (the numbers) and in the title bar (the actions); only a notice is a line of its own, under the chin.

## The question form

* A question waiting for you is pinned over the composer; where it was asked, the transcript shows one secondary line, "Waiting for
  your answer", with an arrow.
* The form is compact: "Question 1 of 2" in small secondary text (only when there are several), the question in semibold, then **one
  row per option**, `ASK_ROW_H` 32 units tall: the option's key (1 to 9) in a small quiet badge, the title on one line, the description
  beside it in smaller secondary text cut at the row's edge, and a check at the right of a picked row (its badge turns solid).
  "Something else…" is the last row, drawn as a field; picked, it is the field you type in.
* More than `ASK_ROWS_MAX` 6.5 rows scroll inside the form, so the form has a fixed tallest size.
* The foot has the keys' hint at the left in small secondary text and "Skip" and "Send" at the right, small and on one line.
* **The composer is never pushed.** The composer and what is pinned over it take at most `COMPOSER_MAX_SHARE` 85% of the column's
  height; when the pinned card is taller than what is left it scrolls inside, and the box and its chin stay whole and at the bottom.

## Styles (card #756)

The chat has styles: the same rows and the same behaviour, drawn with other numbers and colours. The style is picked in Settings ›
General › Appearance ("Style", a segmented switch) and saved as the setting `chat_style`; it applies at the next frame, with no
restart. A value that is absent or that this build does not know is the default.

| Style | Saved as | What it is |
|---|---|---|
| Claude (default) | nothing (the key is absent) | Everything above, unchanged: the golden test `style_756` holds its layout |
| Antigravity | `"antigravity"` | The proposal of card #770 (`design/propostas/antigravity.figcraft`, frame "tokens"): rounder, roomier |
| Moe | `"moe"` | MOE-1556: who speaks is said over the words, and each step is a row of its own in a box, with its code or the end of its command in sight (the ADR that amends 0112; `docs/state-machines/step-in-sight.md`) |

One place says what a style changes: `chat_look::Style::look` returns a `Look`, and the rows read the `Look`. A new style is one more
`Look`; there is no second renderer. The colours of a style apply to the chat column only (the transcript, what is pinned over the
composer, the composer); the sidebar, the title bar and the panels keep the theme's palette.

What the Antigravity style changes, in design units (the frame's points divided by 1.2). **None of it was measured on a reference**: the
frame marks every row "não medido", so these are the proposal's own numbers.

| What | Default | Antigravity |
|---|---|---|
| Space between rows | 10.5 | 15 |
| Answer and message text | 14 on 21 | 13.67 on 20.21 |
| Your message: radius, padding | 14, 16 by 12 | 18.33, 18.33 by 12.5 |
| Tool line (a group's and a single tool's) | plain words | a pill 28.33 tall, 11.67 of side padding, text 12.75, filled with the text colour at 6% (dark) or 5% (light) |
| Steps of an open group, the open plan | under a rule at the left | a card with a thin outline, radius 13.33 (plan 15), 13.33 of side padding |
| A step's output and diff boxes: radius | 10 | 13.33 |
| Thought line | plain words | the same pill as a tool line |
| An error's retry and copy | 24, square | 25, round, with a thin outline |
| A waiting message's controls | small buttons | the same, as pills |
| Thumbnail on a tool line: radius | 4 | 6.67 |
| Question form: radius, padding | 14, 16 | 16.67, 15; options radius 10 and 3.33 apart, key radius 5.83, Skip and Send as pills |
| Composer: radius | 14 | 20, reaching 15.83 past the column on each side (the question over it too), its own soft shadow |
| Colours, dark | the theme's | chat 161616, message and cards 202020, composer 262626, text F5F5F5, secondary 9B9B9B, the frame's accent and status colours |
| Colours, light | the theme's | chat FAFAFA, cards F0F0F0, your message the theme's bubble grey (`Pal::bubble`, EDEDED), composer FFFFFF, text 1A1A1A, secondary 6B6B6B |

Three departures from the frame, on purpose:

* **Contrast.** ADR 0111 keeps every text colour at 4.5:1 on its surfaces. The frame's `color.text_muted` (6A6A6A dark, 9A9A9A light) is
  3.4:1 and 2.7:1, so it is not used: placeholders, arrows and durations take the secondary colour. In the light theme the frame's accent
  and status colours fall under 4.5:1 on the message's surface, so the light theme keeps the palette's own. A unit test checks every text
  and status colour on the three surfaces of both themes.
* **No new behaviour.** The frames draw things that would be new behaviour (a plan with "Review" and "Follow the plan", the folder and
  branch chips inside the composer's box). They are not built: a style changes how the existing rows look, nothing else.
* **Messages waiting.** The frame draws the queue as rows pinned over the composer; Moe draws a waiting message as a faded bubble at the
  end of the transcript with its controls (card #648), and a style does not move it. In the Antigravity style the bubble has the
  style's numbers and the controls are pills.

## Old transcripts

Items written by earlier builds keep drawing: presented files as their cards, a "migrated" divider, and an item of a kind this build does
not know draws nothing. None of them panics.

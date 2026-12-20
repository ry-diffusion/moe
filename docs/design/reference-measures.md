# Reference measures

Numbers only, in logical points (a point is two device pixels on a Retina screen), in our own words. They come from
measuring one window of the reference app on a Retina display, dark theme. Nothing is
copied from it: no files, styles, icons, images, fonts or texts. Anything not confirmed is marked **unverified**.

Moe draws in design units that `z()` multiplies by 1.2 (`ZOOM`), so 38 points is 31.7 units.

## Sidebar (card #709; code in `moe_ui::sidebar_measures`)

| Measure | Reference | In Moe (units → points) |
|---|---|---|
| Row height (top items, pinned, recents) | 38 | `ROW_LIST` 32 → 38.4 |
| Distance from one row to the next | 41 (3 between rows) | `ITEM_GAP` 2.2 → 2.6 |
| Row inset from the column edges | 10 on each side | `SP_2` 8 → 9.6 |
| Corner radius of the selected row | 8 | `ITEM_RADIUS` 7 → 8.4 |
| Selected fill, dark | text colour at 16% over the sidebar | `selected_alpha(true)` 0.16 |
| Selected fill, light | **unverified** (not measured) | 0.09, our estimate |
| Hover fill | **unverified** (needs the pointer; not moved) | Moe's `hover` stays |
| Divider to the chat | 1 point, text colour at about 10% | `line` |
| Sidebar width | 358 on the measured window; **unverified as a default**: the app lets the user drag it | not applied: Moe keeps 248 units (297.6 points) |
| Footer (account row) | 54 tall with a 1-point rule above it | not applied: Moe's footer holds two rows |
| Title bar | 54 tall with a 1-point rule below it | `chrome::BAR_H` 45 → 54 (card #732) |
| Item text | about 15 points, regular; selected row not bolder (**estimated**) | `TXT_BASE` 14 → 16.8 stays |
| Section titles ("pinned", "recents") | smaller, muted, with a fold arrow after; about 13 (**estimated**) | unchanged |
| Top items | icon column, then label; icon about 18 points wide at 12 from the edge (**estimated**) | unchanged |
| Collapse | the column disappears and the chat takes its place; the animation was **not observed** | unchanged |

### Project groups and compact rows (card #735)

Applied on top of the measures above, from `moe_ui::sidebar_measures`.

| Measure | In Moe (units → points) |
|---|---|
| Project row height | the reference row, `ROW_LIST` 32 → 38.4 (it was `ROW_MAIN`, 36 → 43) |
| Project icon | `PROJECT_ICON` 13.4 → 16 (it was 20 → 24) |
| Project name | regular weight, primary text (it was semibold) |
| Gap between projects | `ITEM_GAP` only (the extra 8 units between projects are gone) |
| Section header ("Pinned", a group) | `SECTION_H` 24 → 28.8; 12-unit muted text, fold arrow after the name |
| Working mark | a small pulsing dot at the row's right, in place of the orange glyph and the orange "N working" text |
| Other work folders | no row: a small count that exists only while the project row is hovered, opening them inline under it |

### Sidebar colours seen (dark theme)

| Role | Value |
|---|---|
| Sidebar surface | `#272625` |
| Chat surface beside it | `#191919` |
| Selected row | `#474645` |
| Primary text | `#F0F0F0` |
| Divider | `#3D3B3A` |

Since card #732 Moe's palette (`moe_ui::theme::Pal`) is neutral too; its values are in the next section.

## Palette (card #732; code in `moe_ui::theme::Pal`)

Neutral greys in both themes. The dark values are the ones of the approved design frames (`design/moe.figcraft`); the light
ones are **unverified**: our estimate, the same steps mirrored on a near-white surface (there is no light frame).

| Token | Role | Dark | Light (**unverified**) |
|---|---|---|---|
| `chrome` | sidebar and its part of the title bar | `#262626` | `#EBEBEB` |
| `content` | main area and the title bar over it | `#191919` | `#FAFAFA` |
| `card` | menus, popovers, toasts, dialogs, the composer box | `#303030` | `#FFFFFF` |
| `text` | primary text and icons | `#F0F0F0` | `#1A1A1A` |
| `muted` | secondary text | `#9C9C9C` | `#5C5C5C` |
| `subtle` | the quietest text (disabled, hints) | `#999999` | `#666666` |
| `hover` | hovered row or button | white at 8% | black at 5% |
| `fill` | pressed or "on" fill, key caps | white at 10% | black at 7% |
| `sel` | selected row | text at 16% | text at 9% |
| `line` | dividers | white at 10% | black at 10% |
| `border` | outlines of floating surfaces | white at 12% | black at 16% |
| `bubble` | your message's bubble | the `card` | `#EDEDED` (a white bubble vanished on the near-white chat) |
| `acc` | the one colour, in small points (a dot, a switch, a link) | `#6AABF1` | `#2A62BC` |

### Glass (card #732)

On macOS the window is drawn over the blurred desktop. The root paints `Pal::rail()` (the `chrome` token at
`glass_alpha`: 0.94 dark, 0.96 light; the measured sidebar is within a step of the solid token, so the fill is nearly opaque; the exact opacity is **unverified**) while the sidebar is open, so the sidebar and its part of the title
bar are translucent; the main area and the title bar over it paint the opaque `content`. On Windows and Linux, and on macOS
with "Reduce transparency" on (or `MOE_REDUCE_TRANSPARENCY=1`), the window is opaque and `rail()` is the solid `chrome`.

## Title bar (card #732; code in `moe_ui::chrome` and `moe_ui::kit`)

| Measure | Reference | In Moe (units → points) |
|---|---|---|
| Bar height | 54, 1-point rule under it | `BAR_H` 45 → 54 |
| First button after the window buttons | 101 from the window's edge, on a 358-point sidebar | left pad 76 → 91.2: Moe's sidebar is 297.6 points, and the group must end inside it |
| Segmented switch: track | 33.5 tall, radius 10 | `SEG_H` 28 → 33.6, `SEG_RADIUS` 8 → 9.6 |
| Segmented switch: icon segment | 43 wide, the pill under the selected one | `SEG_ICON_W` 36 → 43.2 |
| Title | about 16.6, regular weight; a "…" menu after it | `TXT_BASE` 14 → 16.8, regular |
| Right icons | one size, no coloured dots | 28-unit buttons; a view with news has a small grey dot |

The plugins' status is taken apart (`chat_look::StatusPlace::Chin`): the mode that is on and the numbers are pieces of the
composer's chin, beside the model; the other modes and the buttons are one menu in the title bar; a notice is one line under the chin.

## Toasts and floating surfaces (card #732; code in `moe_ui::toast`, `moe_ui::owner`)

| Measure | In Moe (units → points) |
|---|---|
| Toast width | `TOAST_W` 320 → 384 |
| Toast padding | `TOAST_PAD_X` 12 → 14.4 at the sides, `TOAST_PAD_Y` 8 → 9.6 above and below |
| Toast height | one line (a title) or two (title, then "owner · body"); never over `TOAST_MAX_H` 58 → 69.6 |
| Title line | mark, title cut at the edge, the action in the notice's colour, the close button: one line, 20 → 24 |
| Progress | a 2-unit hairline along the bottom edge; it adds no line |
| Owner | a human name with an icon ("Repository"), never the plugin's id; the app's own toasts have none |
| Menus, popovers, dialogs, toasts | the `card` surface with the `border` outline and one soft shadow |

## Settings, Task Manager and empty screens (card #740; code in `moe_ui::settings`, `moe_ui::taskmgr`, `moe_ui::welcome`)

Layout and behaviour only; the numbers below are Moe's choices in the reference's proportions, **unverified** against a measured window.

| Measure | In Moe (points) |
|---|---|
| Settings navigation | a flat list on the left, one row per page with its icon and name under quiet section titles, no sub-items or carets (ten pages with Remote, card #749); the search is as wide as the rows; rows are the sidebar's (32 tall, 2.2 apart, radius 7, inset 8, the same selected fill); the column is 200 units (240 points); the last section is Advanced (card #815) |
| Settings title | the panel's own first row, `TITLE_H` 44 tall with a rule under it, inside the dialog |
| Reading column | groups stop at `READ_W` 640; a row is the label and a short grey line on the left, the control at the column's right end |
| Group title | `GROUP_TITLE` 12, muted |
| Page title | `PAGE_TITLE` 18, semibold, no rule under it |
| Segmented controls | the app's switch (`kit::seg_track`/`seg_item`): the option in use on `Pal::pill`, the others on the `fill` track |
| Task Manager columns | name, CPU, RAM, disk: each sorts; a second click flips the direction (names start A to Z, numbers largest first) |
| Usage bars | 2 high under CPU and RAM, the row's share of the total; anything in use shows at least 4% |
| Row actions | shown only while the pointer is on the row |
| Empty screens | no character and no big icon: a title, one short line, one filled button, small pills and a row of shortcuts with their keys, in a column at most `COLUMN_W` 560 wide |

 (for the card that applies the theme to the whole app)

Composer and messages were not measured in this card; the light palette is still an estimate (see Palette). The chat measures from card #672 live in
`docs/research/claude-desktop-chat.md`. A loading state with a 48-point bar, a 1-point seam at 10% of the
text colour and placeholder rows at 7.5% was seen: **unverified** as the live values.

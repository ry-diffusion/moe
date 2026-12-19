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
| Title bar | 54 tall with a 1-point rule below it | not applied: belongs to the chrome |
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

Moe keeps its warm palette (`Pal`): these are for comparing, not for copying. A neutral dark surface (`#1F1F1F`) and a
light one (`#FAFAFA`) also showed up in the theme tokens, but they are **not** what the measured sidebar paints.

## Not measured yet (for the card that applies the theme to the whole app)

Composer, messages and the light palette were not measured in this card. The chat measures from card #672 live in
`docs/research/claude-desktop-chat.md`. A loading state with a 48-point bar, a 1-point seam at 10% of the
text colour and placeholder rows at 7.5% was seen: **unverified** as the live values.

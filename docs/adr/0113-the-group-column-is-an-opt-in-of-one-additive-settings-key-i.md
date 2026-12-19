# The group column is an opt-in of one additive settings key; its filter is window state and it keeps the group order of card #735

Status: accepted
Date: 2026-12-19
Card: #771

## Context

Card #771 asks for a narrow column of icons at the left of the sidebar, one per project group of card #735 plus All and Pinned, as an option that is off by default and must leave the app identical while off. The consequences report expected two new keys (the switch and an order) and asked what the filter does with an empty, renamed or deleted group. Groups are named by position in `moe_core::sidebar_layout` (`Slot::Group(usize)`), not by an id. The council approved the proposal (`design/propostas/coluna-grupos.figcraft`) on 2026-12-19 with three choices: the column closes with the sidebar, the switch carries no brand name, and reordering by drag is left to a later card.

## Decision

1. One additive key, `group_column` in the Host's `Settings` (`Option<bool>`, lenient, not serialised while `None`): the shell writes it only once it is on, so a settings file of before is written byte for byte as before. The switch is `SettingKey::GroupColumn` in Settings › General › Appearance, labelled "Coluna de grupos" / "Group column". 2. The flag lives in `moe_ui::ui::Ui::group_column`, read on every frame, so it applies at once. Off, `Ui::sidebar` adds no element and no style and `sidebar::left_width` is `SIDEBAR_W`: the window is the one of before. 3. The filter (`group_column::GroupFilter`: All, Pinned, Group(position)) is window state in `Ui`, not saved and not sent to the Host. All lists everything; Pinned and a group list only their section; projects in no group show only under All. A click on the lit icon goes back to All. An empty group keeps its header with a line; Pinned with nothing pinned says so. The sidebar's group menu edits through `group_column::edit_groups`, which moves the filter with its group on a move and drops it to All when its group is deleted; a rename keeps the position. A filter whose position no longer exists (another client edited the layout) resolves to All on every frame. 4. The column shows the groups in the order of card #735 and does not reorder them: there is no order key. 5. The activity dot is computed in the sidebar from what it already reads (the sessions listed under a group's projects and `card_badge_state` of the card each works on): amber when a card is in `needs_you`, else the accent when a session is working. No new query, no timer. 6. The column closes with the sidebar. In the Chat tab no icon is lit and a click opens the Code tab on that group. 7. Colours are `Pal` tokens only; the icons are Phosphor's `house` and `bookmark-simple`, already bundled, and a group shows the initial of its name.

## Options considered

A separate saved order for the column: rejected, two orders for the same groups could disagree and would reference groups that no longer exist. Drag to reorder in this card through `LayoutOp::MoveGroup`: left out by the council, to be its own card with its own consequences report. Saving the filter: rejected for now, a saved position would point at another group after an edit on another client; groups need stable ids first. Keeping the column visible while the sidebar is closed: rejected, closed must stay the window of today. Hiding the column in the Chat tab: rejected, the title bar's tab switch would jump sideways on every tab change. A `ShellReads` method for the flag: not needed, `Ui` already carries window state and the web client gets the default (off).

## Consequences

Easier: turning the option off restores the old window with no migration; the remote and web clients are untouched (their `Ui` default is off). Harder: the filter is lost on restart and is not shared between windows; a group edit made by another client while a filter is on can leave the filter on the neighbouring group, since groups have no id. Next: a card for drag-to-reorder in the column; stable group ids if the filter is ever saved. The dot ring uses the opaque `chrome` token, so over a glass window it is a hair off the translucent rail.

# Sidebar gostosa (card #623, absorbs the footer of #617)

Study, decisions, what was built, and the checklist to run before integrate.

**How the study was made:** from working knowledge of each product's sidebar (no live screenshots: the competitor apps
were not installed or opened for this card). Treat the table as notes to re-check with a real screen, not as a
measurement.

## 1. What the competitors do

| Product | Structure | Does well | Confuses |
|---|---|---|---|
| Claude Desktop | "New chat" on top, then Projects, Recents (flat, newest first), search; account row at the bottom with avatar, name, plan and a menu (settings, language, sign out) | One obvious start; recents need no thinking; the footer holds everything about "me" | Long recents get one flat list; no sign of what is running |
| ChatGPT | New chat, search, library, Projects, chats grouped Today / Yesterday / Previous 7 days / by month; account at the bottom | Date groups let you find "that chat from Tuesday" without a title; pin/archive in a row menu | Group labels everywhere on big accounts; archived lives in Settings, hard to find |
| Codex app | Projects with their threads under them, a spinner on a thread that is running, unread dot, archive in a row action | Status is on the row: running and done-unread are visible at a glance | Worktrees/branches are visible concepts; newcomers do not know them |
| Cursor | Agents sidebar: a list of agents with status (running, done, needs input), grouped by project, "New agent" on top | Status first, then the title; "needs input" is clear | Dense; many ids and branch names |
| Conductor | Workspaces (one per worktree) grouped by repo, each with a status glyph and a diff count | Good for the power user: one row = one parallel effort | Workspace names are city names; the counts are technical |
| Lovable | Projects as a grid/list, chat is inside the project; "New project" is the hero | Non-programmers never see a branch or a folder | No recents inside a project, little history |
| Replit Agent | Apps list, each app has its chats; a running badge on the app; "Create Repl" button | Running is on the app, in plain words | Two levels (app, then chat) are easy to lose |
| v0 | New chat, Recents/Favorites, projects; archive by date | Favorites (pins) are cheap; short titles | Search hides in a command palette |
| Bolt | Projects list grouped by date (Today, Last 7 days…), search, "New project" | Date groups, plain names | No status of what is running |

**What repeats and works:** one obvious "new" button at the very top; recents grouped by day; running shown on the row
with a small animated glyph, not a word; the account at the bottom holding settings and the rarely used lists; plain
titles, never ids; technical things (worktrees, branches, counts) folded away.

**What confuses:** ids and branch names in rows; counts like "960" next to a rarely used list; two plus buttons;
status that needs a legend.

## 2. Decisions (FSD, no question to the user)

1. **Folded behind "more":** the discovered worktrees ("Hiding 14 discovered worktrees") become one quiet row,
   "Other work folders (14)" / "Outras pastas de trabalho (14)". Nothing is deleted: expanding shows the same rows as
   before. "Archived · 960" leaves the footer; the number lives only in the account menu ("Archived (960)").
2. **Running:** the existing pulsing dot stays on each row, and the "Projects" header gets a chip with the working
   glyph and "2 working" / "2 trabalhando". The chip is a count of what is running now, in plain words.
3. **Recent grouping:** inside a project's chat list, small headers Today / Yesterday / Last 7 days / Earlier
   (calendar days, local time zone). The order of rows is never changed. A list the user reordered by hand
   (not newest-first), or one with all rows in one bucket, gets no headers instead of repeating ones.
4. **"New" button:** a full-width "New chat ⌘N" button above the search. The old "+" menu stays as a quiet folder-plus
   button at the search row (new project, add existing folder, and still new conversation).
5. **Readable names:** a card's group row shows the card title; the `#id` is no longer printed (it is still in the hover card).
6. **Footer (this is #617):** avatar, "<name> · <bot> ⌄" opening a menu with "Talk to a bot" (@Moe, @Fujoshi, custom
   bots: opens a new chat with "@Bot " typed), "Archived (N)" and "Settings", plus the devices icon at the right
   (opens Settings, where the paired devices are). The name is the first name of the system's full user name (`id -F` on macOS, the passwd GECOS on Linux), else the
   login with a capital, "You" when unknown: Moe has no account name of its own yet. The bot shown is the first bot (Moe, the default, ADR 0083).
7. **Old structure removed (card #683):** `MOE_SIDEBAR=classic` and `classic()` are gone; the sidebar is drawn by `moe_ui::sidebar`
   (`sidebar_top`, `sidebar_tabs`, `sidebar_footer`, `sidebar_list`, `sidebar_recent`, `card_badge`, `session_index`). The menus stay in the shell.

Not touched: sidebar search, the mirror reads of sessions (#612), drag-reorder, multi-select, context menus.

## 3. What was built

- `view/sidebar_recent.rs`: pure recency buckets and header positions (tests).
- `view/sidebar_footer.rs`: the footer, its menu actions (tests: archived toggle, talk to a bot, strings in both
  languages, WCAG AA numbers in both themes).
- `view/sidebar_top.rs`: `new_chat_row`, `more_button`.
- `view/sidebar.rs`: wiring, `classic()` switch, plain card names, running chip, "other work folders".
- `en.ftl` / `pt-BR.ftl`: the `sb-*` keys, added together.
- Animations: none new. Transitions are the existing ones (row slide, pulse). #620 had not landed; its hooks are the
  existing `with_animation` calls, which #620 can swap.

## 4. Before / after

Headless pixel prints were not possible: Moe's headless harness (`TestAppContext`) has no renderer, and gpui's visual
harness needs the real Metal platform. What exists instead are layout tests (`sb-footer`, `sb-new`, `sb-top` boxes).
Text outlines of the two layouts:

```
BEFORE                                 AFTER
[ search…                    ][+]      [ +  New chat              ⌘N ]
Projects                               [ search…                ][📁+]
▾ moe                       3m         Projects            ◔ 2 working
    #608 some title    ● 2m            ▾ moe                       3m
    #609 other        ◔ 1m                 Today
  Hiding 14 discovered worktrees              Some title            2m
  ▸ git-branch  main                          Other               ◔ 1m
    chat                                    Yesterday
-----------------------------              Other work folders (14)
Archived · 960                         -----------------------------
Settings                               (A) Ada · Moe ⌄          [💻]
```

## 5. Checklist before integrate (run on a real window)

Keyboard:
- [ ] Tab reaches, in order: New chat, search, folder-plus menu, rows, footer account button, devices button.
- [ ] Enter/Space on New chat opens the new-chat screen; ⌘N does the same.
- [ ] Footer account button opens the menu with Enter/Space; arrows move; Enter chooses; Esc closes, focus returns to the button.
- [ ] "Archived (N)" opens the archive list; choosing it again closes it.
- [ ] "@Moe" in the menu opens a new chat with "@Moe " in the composer and the caret after it.
- [ ] Devices button opens Settings.
VoiceOver:
- [ ] New chat reads "New chat" (button); the account button reads its tooltip "<name> · <bot>" then "menu"; devices reads "Devices".
- [ ] Recency headers are read as text between the rows; the running chip reads "2 working".
- [ ] The avatar is decorative (no extra "Z" announced before the name).
Look:
- [ ] Light and dark: headers, times, chip and footer readable. Numbers checked in the test: text, muted, subtle and accent
      are all at least 4.5:1 on the sidebar surface; selected rows use `muted` for the time.
- [ ] Narrow sidebar: the footer name truncates, the devices button stays.
- [x] (card #683) `MOE_SIDEBAR=classic` is removed on purpose; the headless render tests `sidebar_render_683` check the layout in light and dark.

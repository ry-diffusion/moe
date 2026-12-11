# Plugin progress notices live in the title bar, not in toasts (amends ADR 0014)

Status: accepted
Date: 2026-12-11
Card: #485

## Context

ADR 0014 draws every `ui.notify` notification as a toast, bottom-right above the composer. A long-running notice (the scm "CI running on fix/…" with a progress bar) stays until the plugin updates it, so it sits over the chat and the status card for minutes. The user asked for these to go to the title bar. ADR 0014 rejected "top-right" because it collided with the title bar and the inspector; a compact in-bar item to the left of the right-side icons avoids that. The WIT API (ADR 0014) and the plugin limits (ADR 0015) are not touched.

## Decision

1. Routing is a pure function of the notification, `toast::route`: progress other than `Progress::None` and no `buttons` goes to the **bar**; everything else (buttons, or no progress) stays a **toast**, unchanged. The `Toasts` model keeps one list per (plugin, id); the two views are filters of it, so an update that drops the progress moves the item from the bar to the toast path by itself, and a dismiss removes it from either.
2. The final state of a progress notice follows the existing toast rules (ADR 0014: sticky stays, others fade after `LIFETIME_MS`). So a red or sticky final stays on screen as a toast; a plain final fades. No new lifetime rule.
3. One bar item shows a spinner (or a thin fill for a fraction), the title truncated, and has an accessible label. Two or more collapse into one chip "N in progress". Clicking it, or Enter/Space on it, opens a popover listing title, body, progress and a close button per item. Below a 760 px window only the icon (and the count) stays. The chip sits between the title and the right-side controls, as a flex item that can shrink, so it never pushes the breadcrumb.
4. The bar reads only the in-memory `Toasts` model (no `host.*`, no database). It is built with the title bar, which already redraws only on `cx.notify`; idle frames add no work (ADR 0055 stage 1, card #481).
5. A setting `progress_in_header` (default on, Settings → general) turns the routing off: with it off every notice is a toast exactly as under ADR 0014. It is the fallback for one release; removing it later is a contract step for a new ADR.

## Options considered

- Make the plugin choose (a new WIT field): breaks the API and the plugins built against it; the existing `progress` and `buttons` already say what we need.
- Drop the final toast for finished notices: loses the "CI failed" signal; ruled out.
- A band or panel: persistent and in the chat column, the reason ADR 0014 avoided them.
- Always on, no setting: the card's consequences review asked for a fallback.

## Consequences

Progress no longer covers the chat. A user who relied on the toast position sees it in the bar; the setting restores the old placement. Notices with buttons never move, so nothing that needs a click is hidden in a popover. Toast and bar share one model, so plugin restart (`retain_app`) and the per-plugin cap work unchanged. ADR 0014 stays accepted for everything not mentioned here.

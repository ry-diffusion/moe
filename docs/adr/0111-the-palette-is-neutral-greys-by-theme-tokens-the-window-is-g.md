# The palette is neutral greys by theme tokens, the window is glass only where the platform and the user allow, and the plugins' status band is taken apart

Status: accepted
Date: 2026-12-19
Card: #732

## Context

Moe had a warm palette and card #709 kept it on purpose. On 2026-12-18 the user asked for the neutral greys of the approved design frames, a sidebar with the blurred-window material, a title bar in the reference rhythm and a compact home for the plugins' status band (card #734 had moved it under the composer behind `chat_look::PLUGIN_STATUS`). The approved design has dark frames only.

## Decision

1. `moe_ui::theme::Pal` is neutral greys in both themes; every screen reads the tokens. The dark values are the approved frames'; the light ones are an estimate marked unverified in `docs/design/reference-measures.md`. Text tokens keep WCAG AA on the three surfaces. Colour is the accent and the three status colours, in small points. A selected row is the text colour at the reference opacity; what is secondary on it uses `Pal::on_sel`. 2. Glass is a global (`theme::Glass`) the shell sets: on only on macOS and only without "Reduce transparency" (or `MOE_REDUCE_TRANSPARENCY=1`). With it the window is blurred, the root paints the translucent `Pal::rail()` while the sidebar is open and the main area and the title bar over it paint the opaque `content`; without it everything is opaque. `Pal::frame_surfaces` is the one place that says which is which. 3. The title bar is 54 points; Chat | Code and Orchestrator | Board are the same segmented switch (`kit::seg_track`/`seg_item`). 4. `chat_look::StatusPlace::Chin` is the new look's place for the plugins' status: the modes that are on and the numbers are separate pieces in the composer's chin, every mode and button is an item of one title-bar menu, and a notice stays one line under the chin. The rollback (`MOE_CHAT_LOOK=0`) keeps the band over the composer. 5. A notice names its owner in words (`moe_ui::owner`), never by plugin id; a toast is at most two lines (`toast::TOAST_MAX_H`).

## Options considered

Keeping the warm palette with neutral surfaces only: rejected by the user. Measuring the light theme on the reference app: not done, it would need changing that app's settings, which the card forbids; an estimate marked as such is honest and easy to replace. Glass by a cfg alone: rejected, "Reduce transparency" is a runtime accessibility setting. Icons in the title bar for each plugin action: rejected, plugins name their own actions and have no icon for them; one menu scales.

## Consequences

Easier: one module to edit to change the look; headless tests check the tokens, the glass rule, the toast height and the status pieces. Harder: the glass opacity and the light palette are estimates until someone measures them. Tests that asserted warm hues now assert greys; the frame golden was re-blessed for the taller bar and footer.

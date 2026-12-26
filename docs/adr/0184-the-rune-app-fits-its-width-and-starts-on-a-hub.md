# 0184. The Rune app fits its width, and starts on a hub

Status: accepted (2026-12-26)

## Context

The app is used on a computer, and should be on a phone through remote access. Its start was an empty conversation: "choose a session".

## Decision

- **Three widths**, the size classes of Material: compact (under 600), medium (under the smallest window of a computer) and expanded. The class travels in the `Kit` (`Width`), so a part that changes with it takes no argument.
- **Compact**: one thing at a time. A bar at the foot goes to the four places (start, issues, conversations, search). What is inside of one takes the whole screen and has an arrow to what it is in: the issues for an issue, the list for a conversation. Settings are a list and then a page. A line of a list has two lines, and work is asked for where the thumb is.
- **Medium**: the column of projects, and the list when it is asked for.
- **Expanded**: the column, the list and the page side by side.
- **The hub** takes the place of the empty conversation, and is a press away: what waits for the person in every project, the projects, who is at work, what ended and the last conversations.
- **Two fingers** on the trackpad go back and forward. The page follows them, and letting go before the point leaves it where it was. Nothing is taken from what scrolls to the side.

## Options

- A second interface for the phone: two of everything, and the one less used rots.
- Hiding what does not fit: the person could not do on the phone what they do on the computer.

## Consequences

Every screen is held to the rules of `moe_kit::check` at 390 by 844 and 744 by 1024 too. The client the daemon serves to a browser is still the old interface until it is replaced by this one (MOE-1278).

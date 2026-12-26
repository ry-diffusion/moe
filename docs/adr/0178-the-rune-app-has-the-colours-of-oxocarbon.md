# 0178. The Rune app has the colours of Oxocarbon

Status: accepted
Date: 2026-12-25
Card: MOE-1261
Supersedes: the colours of 0111 and 0149, for the Rune app only

## Context

The Rune app copied the colours of the current interface, and a test held the two equal. The user asked for the Oxocarbon palette.

## Decision

`moe-kit` (`values.rs`) holds the palette, light and dark, and `moe-term` the sixteen colours of the terminal. Where a colour of the palette does
not reach 4.5:1 on the surfaces text is drawn on, a darker or lighter step of the same hue is used. The current interface keeps its own colours.

The bar of the conversation is a surface of ADR 0176: the words pass under it, blurred. Whatever scrolls there starts below it.

The hues tell things apart (`Hue`): the names of parts are purple, the icons of a list and the states of a card have one each, and the mark of the
open row is pink.

## Consequences

The two interfaces no longer look the same. Only the hues of the projects' initials are still held equal by a test.

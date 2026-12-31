# The program is moe-app and its interface moe-ui: no crate of Moe has the name of the library it is drawn with

Status: accepted
Date: 2026-12-31
Card: MOE-1546

## Context

While there were two interfaces, the new one was called by its library: moe-rune, with moe-rune-app for the program and moe-rune-web for the browser, and moe-app had what both programs shared (ADR 0135, ADR 0177). The one in GPUI is gone, so the name tells apart nothing, and two crates make one program.

## Decision

moe-rune-app is part of moe-app, which is the program. moe-rune is moe-ui, the interface, which still sees the Host only as messages of moe-proto. moe-rune-web is moe-ui-web. The keys of the texts that began with `rune-` begin with `ui-`, and the marker of the bundle is `Resources/moe-owner`. The names of the library, `rune` and `rune-kit`, stay. So does the setting `rune_pages`: it is on people's computers, and under another name what they had open would be lost.

## Options considered

One crate for all: the interface would see moe-host and the disk, which ADR 0135 rules out, and could not be built for a browser. `moe-web` for the browser: there is one, the web view of the system. Leaving it: every new reader asks which of the two is the app.

## Consequences

ADRs, plans and research from before say the old names. A branch from before this needs its files moved when it is merged; git follows most by itself.

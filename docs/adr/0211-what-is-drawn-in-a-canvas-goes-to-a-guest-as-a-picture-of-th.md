# What is drawn in a canvas goes to a guest as a picture of that canvas, and only what cannot be read brings the pictures of the page back

Status: accepted
Date: 2026-12-30
Card: MOE-1395

## Context

ADR 0207 sends a guest of a shared View the page itself, and its item 5 goes back to pictures of the whole page as soon as it has a canvas. Every page with a chart (Chart.js, ECharts, uPlot, TradingView) lost the sharp text for that one box. The script of Moe runs in a world of its own in the page: it may read the canvas, and cannot see which tools draw in it before something is drawn.

## Decision

Amends item 5 of ADR 0207. 1. The script reads each canvas in or near the screen up to ten times a second, using at most a tenth of the page's time, and sends a WebP of it when it is another than before. 2. The daemon keeps the newest of each canvas only, and sends it after the page it is in, so a slow guest skips some and nothing piles up. 3. The copy still runs no script, where a canvas draws nothing: a rule (content: url) shows the picture in its place, with the size the page gives it. 4. A canvas drawn with WebGL, or with a piece of another site in it, still makes the whole page a picture, as a video and a frame of another site do. 5. An empty canvas is never asked what draws in it, because the question would decide it for the page. It is waited for one second, and then the page is a picture, unless it lies over another canvas that can be read.

## Options considered

rrweb's own recording of canvases: it changes the page's own getContext, which our world does not reach, and its player needs scripts on in the copy. The commands of the drawing instead of a picture: the same reach into the page's world. An img in the place of the canvas: the page's rules for canvas would no longer fit it. Scripts on in the copy, held only by the CSP: weaker than a frame that runs none.

## Consequences

A page with charts stays sharp, and its text can be selected. A chart moves at up to ten pictures a second. Charts in WebGL, maps and games are still pictures of the whole page. A guest page that was open since before this version shows empty boxes for the charts until it is loaded again.

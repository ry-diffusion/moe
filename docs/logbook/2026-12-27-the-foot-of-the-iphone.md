# The foot of the iPhone, and the morning the app did not open there

Card MOE-1336.

## What happened

- Since the 26th an installed Moe left an empty strip at the foot of an iPhone. Four fixes changed its size and none took it away.
- 27th, 08:16: v2026.12.236.0 goes to the server with code that measures the page at more moments. From then on the app stays at its loading shape on the phone.
- 08:50: the person says so. 08:57: the start is fixed on the server.
- 09:01: the app opens, and says its sizes to the server's log for the first time. The strip is still there, and now the controls under the message are cut.

## Evidence

- The start: `boot.js` opened the app with a top-level `await`, and `let probe` was declared under it. `measures()` ended in "Cannot access 'probe' before initialization", so nothing after it ran. The test of that code ran a piece of the file, where the line was in the right place.
- The sizes, on a screen of 420x912 with 68 at the clock: at 09:01:28 the window is 844 tall and `100lvh` is 912; at 09:01:36 the window is 912; at 09:01:40 it is 844 again. After a keyboard came and went it is 912.
- The photo of 09:01 is cut at 844: the canvas was 912 tall, and nothing is drawn under the window's edge.

## Why

WebKit starts an installed page with `viewport-fit=cover` shorter than the screen by the strip of the clock ([301108](https://bugs.webkit.org/show_bug.cgi?id=301108)), and gives it the whole screen only while the root element is as tall as the screen. Two others measured the same: [ios-pwa-status-bar-gap](https://github.com/LivingSparks10/ios-pwa-status-bar-gap) on iOS 18, and [frappe-ui 1284](https://github.com/frappe/frappe-ui/pull/1284) on iOS 26. Our rule made the root that tall, saw that the window had grown, and ended itself; the window went back.

## Ruled out

- Making only the canvas taller: it is cut at the window's edge.
- The bar of the clock as `default`: the strip goes to the top.

## Decision

The height of the root is a rule of `app.css` for an installed page, always, and no code turns it on or off. `scripts/boot_test.mjs` runs the whole of `boot.js`.

## Learned

- What only happens on a device needs that device's numbers before the second try, not the fifth.
- A correction that is measured by what it corrects ends itself.
- A test of a file that runs by itself runs all of it.

## Added the same day, 09:35

The decision above did not hold. At 09:17 the phone opened the page with the fixed rule and said a root of 912 and a window of 844: on its iOS, a root as tall as the screen is not enough. Since 09:26 the page tries five known ways, each on top of the last (`fits` in `boot.js`), and says to the log which one gave the whole screen. The one that does stays, and the others go.

## Added the same day, 12:12

At 12:10 the phone (iOS 27.3.1) said a window of 912 at the first try, which is the fixed rule of `app.css` alone, 1.2 s after the start, and the person's photo has the whole screen. So the note of 09:35 was wrong, or half of it: the measure of 09:17 was taken half a second after the start, when the window had not grown yet. Whether it grew after that is not known, so `fits` stays for now: it does nothing when the first try is enough, and says so to the log. It goes, with `screen_said`, when a few more starts say the same.

What was left was the room under the places. The system keeps 34 for its line, and Moe now takes 21 of them, as an iPhone does when it lies.

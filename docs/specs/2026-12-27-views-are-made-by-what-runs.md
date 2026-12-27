# A View is the live screen of something that runs

Card: MOE-1352. It takes the place of the sections "A View in Moe" and "How a recording is a test" of [the first plan](../plans/2026-12-26-views.md), which was read in another way than the person meant.

Status: the first door is built. The person said on 2026-12-27 that the other two come later, and that what they need has to be ready now.

## The problem

The person works on a site, an app for a phone and a native app, from the computer and from the phone. What they make runs in terminals, in tasks and under agents, and to see it they have to go to another window, on the computer where it runs. MOE-1351 answered with a list of things that were kept. That is not it.

In the person's words, 2026-12-27:

- "as views sao para ser em tempo real, tipo as abas do navegador sao as Views"
- "cada view é uma visualização, uma aba em tempo real. uma visualização do Browser de celular"
- "não só abas, as Views podem usar a API do Moe para renderizar Apps mesmo. Tipo, to fazendo um aplicativo para celular ou nativo podem ficar lá"
- "as views tem que ser criada pelos apps. por exemplo qnd ta rodando uma aba do vitest spawna mostar lá em views"

## What it does

A View is a screen that is live now. It is there because something runs, and it goes when that ends. Nobody has to make it by hand.

There are three doors:

| Door | Example | What the person sees |
|---|---|---|
| A program under Moe opens a page | `vitest --ui`, Vite, Storybook, Expo for the web | A line with the program's name, the page live when it is opened |
| An app draws itself through Moe's API | An app made with Rune, a game, a tool with its own window | The app live, and touches and keys go back to it |
| A device runs an app | The iOS Simulator, an Android emulator | The device's screen live, with touches |

Two more that came the same day: a design of the project is a View (card MOE-1312, [ADR 0204](../adr/0204-a-design-is-a-view-drawn-by-the-host-s-own-engine-from-a-doo.md)), and so is a Playwright test while it runs (card MOE-1356). The test is only looked at. Its pictures are the frames Playwright writes to the disk, so there is no way into its browser, and a test that opens no page makes no View. It is only of runs on this computer: one that Moe sent to another machine has its frames there.

In all of them:

- The line is under **Views** in the list of its project, on the computer and on the phone.
- It is seen as a computer or as a phone when it is a page.
- The person takes it with a touch and gives it back, as today.
- A page that nobody looks at is not drawn.

`+` opens a page by its address, and on the computer where Moe runs a site or a search too.

When a program makes a page, Moe says so once, with a button to open it. If the computer does not have the browser yet, the button downloads it: what is missing is asked for where and when it is needed, with its size, and nothing is downloaded before the press (the person, 2026-12-27: "pq n faz o app pedir qnd alguem criar a view?"). The page of that View and the page of a new tab ask the same. When the browser is there the page opens by itself. What already ran when Moe opened is not news.

What tests and agents keep (`view_save`, `moe browser test`) is a result, not a View. It is under **Results**, and only when there is some.

## What it does not do

- A native app that does not use the API is not shown by itself. Its window can only be had by capturing the screen, which needs the person's press each time (standing rule).
- A View of the Host does not reach the internet: it is a page of its computer. A site of the internet, with the person's sign-ins, is a View of the window alone (card MOE-1357): the person said on 2026-12-27 "remova essa barra de navegador, e deixa só as VIews", and of the sites, "leva para as view tbm". It is in the list of the project it was opened in, on the computer where Moe runs. No Host, no agent and no other device hears of it, so the sign-ins stay there. The Browser pane is gone.
- Nothing is recorded.

## The API for apps

A first shape, to be agreed on:

- `moe view open <address>`: a page as a View, for a program Moe did not notice.
- `moe view run -- <command>`: runs an app with `MOE_VIEW` set to a socket of its own. The app sends its name, its size and its pictures, and gets touches, keys and its new size. When it ends the View ends.
- A small crate for Rust, used by Rune, so that an app made with it is a View with one line.

## What is ready for the other two doors

- `ViewKind` in the protocol: page, app, device. The list, the page of a view and the phone already draw one that is not a page: no address, no back and forward, touches and keys as in any other.
- `Views::show` in `crates/moe-daemon/src/views.rs` takes what draws the view, an `Engine` with five things to say: whether it is gone, its size, a touch or a key, whether somebody looks, and its newest picture. `Views::close` ends it.
- Its test is `an_app_shows_its_screen_with_no_browser_engine`.

What is left for each: the second needs the socket of `moe view run` and the crate for apps. The third needs somebody to read the screen of the simulator and to send it touches; an iPhone's needs Apple's simulator on the computer, about 10 GB.

## How anybody checks it

1. With `vitest --ui` started in a terminal, by an agent or by `run_task`, a line "vitest" is under Views of that project within three seconds, and the page is live when it is opened. When it stops, the line goes.
2. A database or an API that opens a port makes no line.
3. On the phone the same line is there, and a touch on the page changes it.
4. A sample app of the API is seen, touched and typed into.

## Open

- Should an iOS Simulator that is booted be a View by itself, or only when an agent or a task starts an app on it?
- Is it right that a View is in the project of what started it, and in no other?

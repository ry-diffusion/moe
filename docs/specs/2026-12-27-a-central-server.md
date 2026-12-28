# A central server: one account, the machines of a person, and a View sent to others

Status: agreed on 2026-12-27. Cards MOE-1377 (the account), MOE-1378 (the machines) and MOE-1379 (a View for others). It builds on [ADR 0192](../adr/0192-a-moe-opens-itself-through-another.md) (a Moe opens itself through another), [ADR 0197](../adr/0197-the-daemon-runs-the-views-and-a-window-only-shows-them.md) (views) and [ADR 0196](../adr/0196-a-design-opens-in-figcrafts-own-page-served-by-moe.md) (tickets).

## The problem

Today one of the person's machines is the hub: the phone enters by it, and the others are reached through it. So:

- When that machine, its `ssh` or the private network stops, the other machines are gone from the phone. It happened more than once.
- Each device is paired by hand with a six-letter code made at another screen.
- There is no person in Moe, only devices: no name, no photo.
- Nobody else can try what is being built.

In the person's words, 2026-12-27: "consegue fazer um Servidor central [...] com suporte a Login? para tipo botar foto de perfil etc, e ele ser o servidor mestre de autenticação, esse tem que estar fora do negocio, pq assim aí a Mesh fica registrada lá ai o login é por la" and "adicione uma funcionalidade de compartilhar uma view para tipo outras pessoas testarem".

## What it does

**The account.** A person signs in at the central's address with GitHub, Google or a passkey (Face ID or Touch ID), and has a name, a photo and the list of their devices and machines. GitHub is the first one offered. One account may have all three; one is only added by who is already signed in, never because an e-mail is the same. A new account needs an invite code, which the owner of the central makes: it works once, for seven days. Taking a device off ends what it has open at once. Moe shows the name and the photo where it shows the computer's user today.

**The owner's panel.** The owner sees every account, makes invites, and makes users who are ready, with a name and a photo, to show Moe to somebody. The code of a ready user opens it as many times as it is typed, for seven days or until the owner ends it.

**The page of Moe.** It is served at `/app`, so there is one address for everything. Put on the first screen of a phone, from here or from the page of the account, it is one app that opens there, and it is in the language of the browser: Portuguese or English.

**Three ways to be in a view that is shared** (card MOE-1390, asked for on 2026-12-27 from a conversation about the first one: "se mudar pra todo mundo atrapalha uma apresentação", "se cada um tem uma tela é melhor para analisarem o projeto", "rolar uma fila pra assumir a apresentação"). All together, as before; a presentation, where one touches and the others wait in line for a turn; and each with the app itself in their own browser. The last is a frame of the real page and not a picture of it: sharp, quick, with a way through it and a sign-in of their own. Not by the address of the computer, which is only good in its own network and which a page of `https` may not show; the requests go by the line the Moe has, to that one program. For the other two, a script in the page tells the others what it is made of and what changes in it, and their browser draws that (card MOE-1392, asked for on the same day: "faz isso"): sharp words and less to send. Where a page cannot be copied, a canvas or a video, the picture stays.

**The account in the app.** At `/app` the settings have the page of the account, with the session of that page: the name and the photo, the ways in, the computers and the devices, and for the owner the other people and the invites (card MOE-1387). The page at `/account` stays for who is out: signing in, an invite, and the yes to a new computer. Moe on a computer has no such page: what it holds is the credential of the computer, which must not change the account.

**The pages may be at another address.** The person's are at Cloudflare Workers, which sends files from near who opens them, and this server is only what they ask (card MOE-1384).

**The machines.** Each Moe is added to the account once, at its own screen, with the system's confirmation (Touch ID or the password). From then on it keeps a line to the central over HTTPS, as it does to a hub today: no port opens on it, and it needs no `ssh` and no private network. A device that is signed in sees every machine that is on and opens it with a tap. No code is typed.

**A View for others.** On a View the person presses Share and gets a link. Who opens it sees that View live and tries it. The person sees who is in, and ends it whenever they want.

- Everybody in it sees the pointer of each of the others move, with a name and a colour, as in Figma.
- A guest needs no account: only the link, and a name they type. They may touch and type. The link is good for 24 hours.
- The link is of one View. It gives nothing else: no list, no conversation, no terminal, no file, no address bar.
- The page of a guest is small and has no Moe in it: the shared page or a picture of it, touches and keys.
- A guest stays in the site that was shared. A link in it to another address of the computer opens nothing.
- It ends at its time, when the person ends it, when the View ends, or when Moe closes.
- A site with the person's own sign-ins (ADR 0205) cannot be shared: the Host never has it.

## Who decides what

The central says who somebody is. Each Moe still decides what they may do, writes it in its own log, and can refuse.

- A Moe takes only the account it was added to, by the number of the account it kept, not by a name or an e-mail.
- The central proves a device with a signed ticket that is good for one machine and two minutes. A Moe checks the signature with the key it kept when it was added.
- The machine keeps its shares and rules them. The central only carries the bytes.
- The local user of a machine never needs the central: with it down, Moe on the computer works as before, and pairing by code stays.

**What this trusts:** who controls the central can enter the machines added to it, as is so for a hub today (ADR 0192). The screen that adds a machine says so.

## Where it runs

It is one Go program with its store in one SQLite file (`central/`), so it runs anywhere a container does. The person chose Railway: outside of the company's machines and of their own, always on, with a volume for the store and a certificate that renews itself.

Checked against Railway's documentation on 2026-12-27: a WebSocket may stay open for as long as it wants, also with nothing on it. The Hobby plan is 5 dollars a month with 5 dollars of use in it; memory is 10 dollars a GB, and what goes out 0.05 a GB. There is no region in South America; the nearest is in Virginia. With a volume there is a short stop at each new version, so the lines have to come back by themselves, as they do today.

The address and the keys are given to it when it is published. None is in the repository.

## What it does not do

- No conversation, card, file or terminal is kept there: only accounts, keys of devices and machines, and shares.
- No teams, no permission for each project, no payment.
- No search for other people's Moes.
- It does not take the page of Moe away from who runs their own hub.

## How anybody checks it

1. On a phone that never saw Moe: open the address, sign in, and see the computers that are on. No code was typed.
2. With the machine that is the hub today turned off, the laptop still opens from the phone.
3. A device taken off the account loses what it had open within two seconds and cannot come back without signing in.
4. A ticket for one machine is refused by another, and by the same one after two minutes.
5. A person without an account opens a shared link, taps a button of the page and the owner sees it happen. Every other request with that link's right is refused by the machine: each command of the protocol is tried in a test.
6. When the share ends, the guest's page says so and nothing more arrives.
7. With the central off, Moe on the computer works.
8. Two guests and the owner in one View see each other's pointers move, and the pointer of who leaves goes.

## Answered by the person, 2026-12-27

1. How a person signs in: "todos acima, e o github pq né".
2. Who may make an account: "um codigo de convite".
3. A guest: only the link, and they may touch, "e aí é igual o Figma, mostra os cursorzinhos mexendo".
4. A panel "pq tipo, criar usuarios pre-definidos para mostrar"; hosted on Railway, written in Go ("usa GO po"); the page of Moe in two languages, at `/web` of the same address.
5. Later that day: "melhor deixa [...]/app e ajusta o PWA para ficar certo". `/web` leads there.

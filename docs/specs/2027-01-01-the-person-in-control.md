# The person in control: what is planned, what goes on now, and what came of it

Status: agreed on 2027-01-01 ("Quando pesa"; the plan beside the conversation; every orchestrator is taught it). The page "Visão geral" is beside the conversation or wherever it is seen easily: how is under "The project at a glance", proposed the same day. Thought out with the skill gud-ux.

In the person's words: "fazer um bagulho para o agente fazer um summary do que ele tá fazendo, tipo > Estou fazendo X, para poder ter uma visão global do desenvolvimento do projeto"; "as consequências não têm que ser visíveis para a pessoa?"; "para eu estar no controle, o orquestrador mostrar os planos para revisar".

## Who and what for

An operator who leads several agents in several projects, at a wide screen and on a phone. The task: see where the project goes, and turn it before it is expensive. A mistake costs hours of work in a wrong direction, or something published that cannot be taken back. Approving everything is no control: whoever approves the tenth equal question does not read it.

## What was wrong on 2027-01-01 (read in the code and in the use of that day)

1. **Critical.** An agent can write that the person accepted the consequences (`spawn_worker` with `acknowledged`), and the orchestrator did it for MOE-1561 and MOE-1572 without showing them.
2. **Serious.** The report is shown as one word, "Alto", and inside the card as scores from 0 to 5 and "mitigações". MOE-1572 was "Alto" only because it is long to review: the word does not tell that from what cannot be undone.
3. **Serious.** The orchestrator starts what it planned. The plan is in docs/plans, which nobody is called to read.
4. **Serious.** What an agent does now is known by Moe (`place.doing`, the words of its last step) and is shown nowhere but under a script. The lists say "trabalhando" or "parado".
5. **Moderate.** No page answers "where is this project": Home says what waits in all of them, the board says where each card is.

## Before: the plan

Every plan is a file in docs/plans, and the plan that opens beside the conversation is that file: what the person answered is what stays, and the page Planos has all of them. Moe refuses a plan that is not there.

For a request that weighs, the orchestrator sends a plan and waits. A plan has: what it understood, what changes for the person, the steps (each with who does it), the impact, and what is left out. It is an artifact that opens beside the conversation by itself when it arrives (once for each version: closed, it stays closed), a card in the conversation, and something that waits for the person in the lists and on the phone. Where there is no room beside the conversation it does not cover it: the card says that it waits.

An answer written in the conversation counts as one pressed: the agent says it got a yes, and Moe takes the person's own last words since the plan, keeps them with the answer and shows them. With no word of the person since the plan, Moe refuses.

The answers: **Pode começar**, **Mudar algo** (words on the whole or on a step, a step taken out or put before another) and **Agora não**. A changed plan comes back with only what changed marked. An agent that finds the plan is wrong in the middle sends the part that changes, and the rest goes on.

It asks when it weighs, in every project. It weighs when one of these is true: it cannot be undone; it is published, sent or paid; it touches what the person has saved; it takes more than one card. A small request that was asked for in so many words just starts.

## The impact, in words

Three questions, each with a sentence: **O que muda para você?** **Dá para voltar atrás?** (sim / sim, mas / não, with how) **O que pode dar errado, e como eu evito?** The scores stay under "Ver detalhes". In a list there is no "Alto": there is what it is, when it is, as "não dá para desfazer", "mexe em dados salvos", "muito para revisar".

Only the person accepts, by a press or by their own message that Moe itself reads. The log says how: "Você aprovou o plano …", with their words when it was in words. With the council on (FSD), it says "O conselho", and never the person.

## During: one sentence of each agent

"Estou fazendo X." The agent writes it, in the first person, in the person's language, up to 90 letters, about what it is for and not the command, when it begins a part of the work. Beside it, since when. With no step for 10 minutes it says "sem novidade há 11 min", which is a fact, and not that it is stuck, which is a guess. With no sentence, the words of its last step; with none, "trabalhando". Moe never makes one up.

It shows on the page below, in the list of the sidebar, on the card, and in the columns.

## After: what came of it

Each step of the plan: done, changed (and how) or left out (and why), with the version it is in. What was left out never disappears.

## The project at a glance: Visão geral

What a person who leads agents asks many times an hour is "what goes on, and does anything need me?". It is answered with no press:

- **A line that is always there**, over the conversation of the project and under its name in the sidebar, at every width: "2 trabalhando · 1 espera por você". With nothing going on it says so once, and takes no room in the sidebar.
- **A press on it opens Visão geral beside the conversation**, as a pane, so the answer and the one who can change it are seen together. It stays open from one conversation of the project to another, and is as the person left it the next time. In a window with room for three columns it is open from the start. On a phone it is a page, with the way back.

In it, in this order, a part with nothing left out: what needs the person (with its buttons there), what goes on now (each agent, its sentence and since when), the plan at work with how far it is, and what was delivered today. With nothing at all: what was delivered last, and a field to ask for something. A plan that waits comes before it in the same place, as another tab.

## The states it has to hold

No agent at work. An agent that waits for the plan of its account. No connection: everything stays with its age, and nothing says "agora". Two devices answer the same plan: the first counts and the other says who answered. An answer that did not reach the computer: it is kept and said. A plan that grew old while the person was away: what changed since is at the top.

## The order

1. The plan to review, beside the conversation; nobody accepts in the person's name; every orchestrator is taught both, the ones already open too (MOE-1575).
2. "Estou fazendo X", the line that is always there, and Visão geral beside the conversation (after MOE-1572, which changes what is beside a conversation).
3. The impact in words on the card and in the lists, and a step of a plan taken out or put before another.

## How anybody checks it

A week of use: how many plans were answered, how many were changed (none changed means nobody reads), how long one waited, and how often work was thrown away after it began.

## Still open

- A plan that waits is not told to the phone by a notification yet; it is in its lists.
- After Moe opens again, a plan waits in the lists only once its conversation was read from the disk.

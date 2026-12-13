# With FSD on, the council answers the orchestrator's AskUserQuestion forms, except the user's own (amends ADR 0029)

Status: accepted
Date: 2026-12-13

## Context

ADR 0029 says a council never answers an `AskUserQuestion` form. With Full Self Developing on, the orchestrator still opens forms ("may I start #561-#563 despite friction 4?") and the user has to answer them, which defeats FSD. The user asked: with FSD on, the council takes over those questions and only the ones that are explicitly the user's reach them.

## Decision

1. Scope. With FSD on for the project (`council::fsd_enabled`), an `AskUserQuestion` form of the project's orchestrator session (role `coordinator`) goes to the council: the same flow, budget (ADR 0043, shared), per-call timeout and guardrails as today (a framing built from the form's own options, then two rounds of three members). Forms of workers and of normal chats never go. With FSD off nothing changes.
2. Which forms. One question, single-select, at least two options. Forms with several questions or a multi-select stay with the user (the council votes on one choice).
3. The user's own. A form stays with the user when (a) the council guardrails (ADR 0029: irreversible, outward-facing, deleting data or worktrees) match the question or any option, or (b) the orchestrator marked the question as the user's by setting its `header` to the reserved word "Usuário" (also accepted: "User", "Usuario"; case and spaces ignored). The marker is validated by the transcript type (`Question::is_users`), not by the prompt; the orchestrator prompt names it only when FSD is on.
4. Decided by a clear majority only. A tie, low confidence (the conservative fallback of ADR 0029 does not apply to forms), a timeout, no budget, a missing agent CLI or any other failure leaves the form open for the user, as today. The first option stands for the conservative side only inside the framing; a conservative fallback never answers a form.
5. The answer. The winning option answers the form as if the user had picked it (the agent receives the same `answers`), and the form keeps a visible record: "Decidido pelo conselho: B) ... (placar B 2 · A 1)". The decision is stored as every council decision (card note, Council decisions list).
6. Override. While the form is still the last item of the conversation (the turn has not moved past it) the answered form shows a button per other option. The agent already has the council's answer, so the override goes out as a message ("I overrule the council's answer ... I choose ...") through the normal send path. Once anything follows the form, the button is gone and the user simply types a message.
7. Orchestrator prompt. With FSD on it says: accepting consequences (friction 4 or more without an irreversible report) and ordering cards go to the council through the card's `needs_you` note and the consequences gate, not to a form; a form is only for the user's own choices, marked with the header "Usuário".

## Options considered

Answering all forms including multi-question ones: needs a vote per question and a merged answer; later if wanted. Hold the agent's reply to allow a true override: needs a timer, and blocks the turn. A prompt-only rule without a code-side marker: the council would answer a form the orchestrator meant for the user whenever the prompt was ignored.

## Consequences

The orchestra no longer stalls on forms with FSD on, and every decision is auditable and can be overruled by a message. The council costs tokens per form (budgeted). The reserved header is a new contract between the prompt and the parser. A worker's own form, ADR 0029's other limits and the FSD-off path are unchanged.

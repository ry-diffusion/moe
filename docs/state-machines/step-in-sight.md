# A step in the style that shows each one

Card MOE-1556. In the code: `moe_kit::talk::step::How`, `how` in `crates/moe-ui/src/view/talk/boxes.rs`, and the rest after an end in `moe_ui::talk::Conversation` (`is_end`, `rest`, `tick`).

Only the style "moe" draws these. A run of `run_task` and what Moe did to a card are in the same box (`moe_kit::talk::step::card`), with the states they have in every style. The words are the ones of Brazilian Portuguese. No state is told by its colour alone: each has its icon and its words.

| State | Event | Goes to | Condition | What else happens |
|---|---|---|---|---|
| none | the agent begins a step | runs | | "Executando"; a command has room for 5 lines at once, whatever came |
| runs | more output comes | runs | | the last 5 lines; the box keeps its height |
| runs | the agent asks the person for a permission | waits for the person | it is the last step that runs before the question | "Espera você"; nothing moves |
| waits for the person | the person answers | runs | | |
| runs, waits for the person | it ends well | rests | it is a command, and this window saw it end | "Executou" and how many lines; the box keeps its height |
| runs, waits for the person | it ends well | done | it is no command | what came of it |
| rests | 8 seconds pass | done | | a long output folds to its last 3 lines |
| runs, waits for the person | it fails | failed | | "Falha ao executar" and its last 9 lines |
| runs, waits for the person | the agent is not at work any more, or the computer does not answer | lost | nobody told how it ended | "Começou" and "Sem resposta", and nothing moves: it says neither that it runs nor that it ended |
| lost | the computer answers again and the agent is at work | runs | | |
| lost | the end comes late | done, failed | | |
| runs, waits for the person | the person stops the turn before the step ends | interrupted | | `cut` on the step, status `Failed`: "Interrompido", quiet |
| runs, waits for the person | the turn ends any other way before the step does | unanswered | | `cut` on the step, status `Done`: "Sem resposta", quiet |
| interrupted, unanswered | the end comes late | done, failed | | `cut` goes away and the status it brought is the real one |

A step that was already over when the conversation was read begins in done or failed, or in interrupted or unanswered when it is `cut`: it has nothing to rest from.

Interrupted and unanswered are the same in the three styles of the chat (MOE-1561): a word beside the step, never the colour of an error, and "1 interrompido" or "1 sem resposta" in the line that folds several steps. Neither is a failure nor a success for the orchestrator (`orchestrator::decide`), and a call to one of Moe's tools that is cut is drawn as any other tool, with no card of its own.

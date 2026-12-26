//! What a project's `docs/` is for, as every agent is told. The person reads the same five folders in the app.

/// Told to the orchestrator in its brief, and to every session by Moe's MCP server when it connects: a brief is read once in the life of a
/// conversation, and the ones that were there before this text would never know it.
pub const RULES: &str = "The project's memory is in docs/, in five folders the user reads in the app. What has to outlive a conversation goes in one of them, and nowhere else:
- docs/adr: a decision that holds for the whole project. Only with the adr tool; an old one is superseded, never rewritten.
- docs/specs/<YYYY-MM-DD>-<name>.md: what is going to exist, written before it is built, when it takes more than one card or can be read in two ways: the problem, what it does and does not do, how anybody checks it, what is still open. The user agrees with it first, and it changes only when that agreement does.
- docs/plans/<same name>.md: how a spec gets done: steps in order, each with its card, its files and its check. Tick a step (- [x]) when it lands.
- docs/logbook/<YYYY-MM-DD>-<name>.md: what happened, after an incident, an investigation or a change that surprised: context, times, evidence (numbers and log lines, never secrets or personal data), what was ruled out, the decision and who took it, what was learned. Only add to it: a correction is a new entry that links the old one.
- docs/state-machines/<area>.md: anything with states and rules: a table of state, event, next state, condition and effect, and what happens to an event that does not fit. It changes in the same commit as the code.
Before you work, read what these folders have about the area; when a problem comes back, the logbook comes first. Link each file to the one it came from and to its card, and name code by its symbol (Type::method), not by its line. Small work needs none of this: the card is enough. Write in the language the folder already uses, or else the user's.";

/// The folders besides the decisions, which have a tool and a list of their own.
pub const OTHERS: [&str; 4] = ["specs", "plans", "logbook", "state-machines"];

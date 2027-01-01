//! What a project's `docs/` is for, as every agent is told. The person reads the same five folders in the app.

use std::borrow::Cow;
use std::fmt::Write as _;

/// Told to the orchestrator in its brief, and to every session by Moe's MCP server when it connects: a brief is read once in the life of a
/// conversation, and the ones that were there before this text would never know it.
pub const RULES: &str = "The project's memory is in docs/, in five folders the user reads in the app. What has to outlive a conversation goes in one of them, and nowhere else:
- docs/adr: a decision that holds for the whole project. Only with the adr tool; an old one is superseded, never rewritten.
- docs/specs/<YYYY-MM-DD>-<name>.md: what is going to exist, written before it is built, when it takes more than one card or can be read in two ways: the problem, what it does and does not do, how anybody checks it, what is still open. The user agrees with it first, and it changes only when that agreement does.
- docs/plans/<YYYY-MM-DD>-<name>.md: every plan, the ones the user answers and the ones that say how a spec gets done (by the same name): steps in order, each with its card, its files and its check. Tick a step (- [x]) when it lands.
- docs/logbook/<YYYY-MM-DD>-<name>.md: what happened, after an incident, an investigation or a change that surprised: context, times, evidence (numbers and log lines, never secrets or personal data), what was ruled out, the decision and who took it, what was learned. Only add to it: a correction is a new entry that links the old one.
- docs/state-machines/<area>.md: anything with states and rules: a table of state, event, next state, condition and effect, and what happens to an event that does not fit. It changes in the same commit as the code. The user reads it as a diagram, which Moe draws from that table. Any other diagram, in any of these files, is a ```mermaid block, and Moe draws it too.
Before you work, read what these folders have about the area; when a problem comes back, the logbook comes first. Link each file to the one it came from and to its card, and name code by its symbol (Type::method), not by its line. Small work needs none of this: the card is enough. Write in the language the folder already uses, or else the user's.";

/// The folders besides the decisions, which have a tool and a list of their own.
pub const OTHERS: [&str; 4] = ["specs", "plans", "logbook", "state-machines"];

/// The names the columns of a table of states have, in the languages of the folders.
const FROM: [&str; 4] = ["state", "estado", "from", "de"];
const EVENT: [&str; 2] = ["event", "evento"];
const TO: [&str; 8] = ["goes to", "next state", "next", "to", "vai para", "próximo estado", "próximo", "para"];
/// Not a state, but all of them: a line from each would hide the others, and the table says it.
const ANY: [&str; 5] = ["any", "qualquer", "qualquer um", "all", "*"];
/// Letters of what is said on one arrow. The table has the rest.
const ARROW: usize = 48;

/// A document with the diagram of its first table of states over that table. What stays in the same state is in the table alone.
pub fn with_diagram(md: &str) -> Cow<'_, str> {
    drawn(md).map_or(Cow::Borrowed(md), Cow::Owned)
}

fn cells(line: &str) -> Option<Vec<&str>> {
    let inside = line.trim().strip_prefix('|')?;
    Some(inside.strip_suffix('|').unwrap_or(inside).split('|').map(str::trim).collect())
}

fn drawn(md: &str) -> Option<String> {
    let lines: Vec<&str> = md.lines().collect();
    let rule = |l: &str| cells(l).is_some_and(|c| c.iter().all(|c| !c.is_empty() && c.chars().all(|c| matches!(c, '-' | ':'))));
    let (head, [from, event, to]) = lines.windows(2).enumerate().find_map(|(n, pair)| {
        let names: Vec<String> = cells(pair[0])?.iter().map(|c| c.to_lowercase()).collect();
        let at = |of: &[&str]| names.iter().position(|n| of.contains(&n.as_str()));
        rule(pair[1]).then_some((n, [at(&FROM)?, at(&EVENT)?, at(&TO)?]))
    })?;
    // In the order they come, so that the first one is where it starts.
    let mut states: Vec<String> = Vec::new();
    let mut arrows: Vec<(usize, usize, Vec<String>)> = Vec::new();
    let clean = |s: &str| s.replace(['`', '*', '"', ';', '#'], "").trim().to_string();
    for row in lines[head + 2..].iter().map_while(|l| cells(l)) {
        let cell = |at: usize| row.get(at).copied().unwrap_or_default();
        let (said, goes) = (clean(cell(event)).replace(':', " "), clean(cell(to)));
        for state in cell(from).split(',').map(clean) {
            let none = |s: &str| s.is_empty() || ANY.contains(&s.to_lowercase().as_str());
            if none(&state) || none(&goes) || state == goes {
                continue;
            }
            let mut number = |s: &str| {
                states.iter().position(|x| x == s).unwrap_or_else(|| {
                    states.push(s.to_string());
                    states.len() - 1
                })
            };
            let (a, b) = (number(&state), number(&goes));
            match arrows.iter_mut().find(|x| (x.0, x.1) == (a, b)) {
                Some(arrow) => arrow.2.push(said.clone()),
                None => arrows.push((a, b, vec![said.clone()])),
            }
        }
    }
    if arrows.is_empty() {
        return None;
    }
    let mut out = String::from("```mermaid\nstateDiagram-v2\n");
    for (n, name) in states.iter().enumerate() {
        let _ = writeln!(out, "    state \"{name}\" as s{n}");
    }
    out.push_str("    [*] --> s0\n");
    for (a, b, said) in arrows {
        let said = crate::text::ellipsize(&said.join(" / "), ARROW);
        let _ = writeln!(out, "    s{a} --> s{b}{}{said}", if said.is_empty() { "" } else { ": " });
    }
    out.push_str("```\n");
    let (before, after) = lines.split_at(head);
    Some(format!("{}\n{out}\n{}\n", before.join("\n"), after.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD: &str = "# A card\n\nIt is in one lane.\n\n| State | Event | Goes to | Condition |\n|---|---|---|---|\n| inbox | a worker starts | building | a slot |\n| `building` | it is done: all | validating | |\n| building | it needs an answer | needs_you | |\n| validating | it passes | validating | |\n| validating, ready | it is sent back | building | |\n| validating | it fails | building | |\n| any | it goes back | inbox | |\n| needs_you | it is answered | any | |\n\n## What does not fit\n";

    #[test]
    fn a_table_of_states_is_drawn_over_itself() {
        let drawn = with_diagram(CARD);
        let diagram = drawn.split("```").nth(1).unwrap();
        let wanted = "mermaid
stateDiagram-v2
    state \"inbox\" as s0
    state \"building\" as s1
    state \"validating\" as s2
    state \"needs_you\" as s3
    state \"ready\" as s4
    [*] --> s0
    s0 --> s1: a worker starts
    s1 --> s2: it is done  all
    s1 --> s3: it needs an answer
    s2 --> s1: it is sent back / it fails
    s4 --> s1: it is sent back
";
        assert_eq!(diagram, wanted);
        // The words and the table are all still there, after it and before it.
        let without = drawn.replace(&format!("```{diagram}```\n\n"), "");
        assert_eq!(without.trim_end(), CARD.trim_end());
        assert!(drawn.find("It is in one lane.") < drawn.find("```") && drawn.find("```") < drawn.find("| State |"));
    }

    #[test]
    fn what_has_no_such_table_is_as_it_was() {
        for md in ["# Words", "| A | B |\n|---|---|\n| 1 | 2 |\n", "| Estado | Evento | Vai para |\n|---|---|---|\n| qualquer | cai | parado |\n", "| State | Event | Goes to |"] {
            assert!(matches!(with_diagram(md), Cow::Borrowed(_)), "{md}");
        }
        assert!(with_diagram("| Estado | Evento | Próximo |\n|:--|:-:|---|\n| parado | liga | ligado |\n").contains("s0 --> s1: liga"));
    }
}

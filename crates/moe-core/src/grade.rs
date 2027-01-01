//! How strong an agent is, by a name agents ask for (MOE-1553, ADR 0226). The person says which engine and which model each one is, so who
//! asks names no model, and another engine for all of them is a change in one place.

/// From the smallest on, each with the model of Claude it is while the person chose none.
pub const GRADES: [(&str, &str); 4] = [("lite", "haiku"), ("normal", "sonnet"), ("hard", "opus"), ("extreme", "claude-fable-5-2")];

/// Past this much of its plan, in percent, an engine leaves what is new to the spare one of the grade.
pub const NEARLY: u8 = 80;

/// Where the spare of `grade` is, in the roles of the settings.
pub fn spare_of(grade: &str) -> String {
    format!("{grade}-spare")
}

/// The one an agent that changes nothing begins with: it searches and reads.
pub const READS: &str = "lite";

/// The effort of a design card that says none (the owner asked for it on 2026-12-18: "o Agente de Design tem que ser Opus", which is hard).
pub const DESIGN: &str = "hard";
/// The effort of a card that says none.
pub const USUAL: &str = "normal";

/// A card is a design card when it has `FigCraft` frames linked or its title starts with "Design" (any case).
pub fn is_design_card(title: &str, has_frames: bool) -> bool {
    has_frames || title.trim_start().get(..6).is_some_and(|p| p.eq_ignore_ascii_case("design"))
}

/// The effort of an issue, as its screens say it, from what is written on it. A Claude model of a grade is that grade. `None`: it asks
/// for a model by its name.
pub fn effort_of(model: Option<&str>, title: &str, has_frames: bool) -> Option<&'static str> {
    let Some(model) = model.map(str::trim).filter(|m| !m.is_empty()) else {
        return Some(if is_design_card(title, has_frames) { DESIGN } else { USUAL });
    };
    GRADES.into_iter().find(|(g, claude)| g.eq_ignore_ascii_case(model) || *claude == model).map(|(g, _)| g)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_issue_says_its_effort_and_a_design_one_is_hard() {
        assert_eq!(effort_of(None, "Fix the scroll", false), Some("normal"));
        assert_eq!(effort_of(Some(" "), "Design: tabs", false), Some("hard"));
        assert_eq!(effort_of(Some("Lite"), "Design: tabs", true), Some("lite"));
        assert_eq!(effort_of(Some("opus"), "x", false), Some("hard"));
        assert_eq!(effort_of(Some("some-model"), "x", false), None);
    }
}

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

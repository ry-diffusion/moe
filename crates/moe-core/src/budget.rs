//! The card token-budget rule, shared by every place that enforces it.

/// True when a budget is set (`> 0`; 0 or none means unset) and `spent` has reached it.
pub fn over_budget(spent: i64, budget: Option<i64>) -> bool {
    budget.is_some_and(|b| b > 0 && spent >= b)
}

#[cfg(test)]
mod tests {
    use super::over_budget;

    #[test]
    fn budget_predicate() {
        assert!(!over_budget(1_000_000, None));
        assert!(!over_budget(10, Some(0)), "zero means unset");
        assert!(!over_budget(499, Some(500)));
        assert!(over_budget(500, Some(500)));
        assert!(over_budget(600, Some(500)));
    }
}

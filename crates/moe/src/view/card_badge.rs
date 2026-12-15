//! The card state a worker or reviewer session row shows in the sidebar: the kinds live in `moe_ui::card_badge`; what stays here is the
//! test that ties them to the Host's `sent_back`.

#[cfg(test)]
mod tests {
    use moe_host::host::sent_back;

    fn ev(kind: &str, text: &str) -> moe_db::CardEvent {
        moe_db::CardEvent { id: 0, card_id: 1, at: 0, kind: kind.into(), text: text.into() }
    }

    #[test]
    fn sent_back_reads_the_last_move() {
        let back = [ev("move", "building → validating"), ev("gate", "FAIL x"), ev("move", "validating → building: gates failed")];
        assert!(sent_back(&back, None));
        assert!(sent_back(&[ev("move", "ready → building: integration failed")], None));
        // A reviewer's free-text rejection counts too: the log has the move, not the words.
        assert!(sent_back(&[ev("move", "validating → building: tests miss a case")], None));
        let again = [ev("move", "validating → building: x"), ev("move", "needs_you → building")];
        assert!(!sent_back(&again, Some("gates failed: old")));
        assert!(!sent_back(&[ev("lease", "leased")], None));
        // No move logged: fall back to the note text.
        assert!(sent_back(&[], Some("gates failed:\nx")));
        assert!(!sent_back(&[], Some("started")));
    }
}

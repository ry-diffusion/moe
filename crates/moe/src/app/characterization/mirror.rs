//! Card #461: the settings, projects and plugin views read `Moe::mirror`. Every writer of what they show
//! leaves the mirror equal to the host, and a write that changes nothing keeps the same `Arc`.

use std::sync::Arc;

use gpui::TestAppContext;
use moe_core::permrules::{PermRule, Verdict};
use moe_core::sleep::LimitMode;
use moe_host::keep_awake::KeepAwakeMode;

use super::{moe, settle};

#[gpui::test]
fn the_mirror_follows_the_writers(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let tmp = std::env::temp_dir().join("moe-mirror-461");
    std::fs::create_dir_all(&tmp).unwrap();
    // A project writer posts its change and the mirror follows when the Host answers (card #507): each step settles first.
    m.update(vcx, |m, cx| m.add_project(tmp.clone(), cx));
    settle(&m, vcx);
    let first = m.update(vcx, |m, _| {
        let host_projects = m.with_host(move |h| h.projects.clone());
        assert!(m.mirror.projects.contains(&tmp) && *m.mirror.projects == host_projects);
        m.mirror.projects.clone()
    });
    m.update(vcx, |m, cx| m.add_project(tmp.clone(), cx));
    settle(&m, vcx);
    m.update(vcx, |m, cx| {
        assert!(Arc::ptr_eq(&first, &m.mirror.projects), "a no-op write keeps the Arc");
        m.remove_project(&tmp, cx);
    });
    settle(&m, vcx);
    m.update(vcx, |m, cx| {
        assert!(!m.mirror.projects.contains(&tmp));

        let rule = PermRule { verdict: Verdict::Allow, tool: "Bash".into(), pattern: Some("ls *".into()), project: None };
        m.set_perm_rules(vec![rule.clone()], cx);
        m.set_keep_awake_mode(KeepAwakeMode::Always, cx);
        m.set_limit_mode(LimitMode::Migrate, cx);
        // Card #509: the facts travel in the snapshot the actor publishes after each write; the mirror follows when the shell takes it.
    });
    settle(&m, vcx);
    m.update(vcx, |m, cx| {
        assert_eq!(*m.mirror.perm_rules, vec![PermRule { verdict: Verdict::Allow, tool: "Bash".into(), pattern: Some("ls *".into()), project: None }]);
        assert_eq!(m.mirror.keep_awake_mode, KeepAwakeMode::Always);
        assert_eq!((m.mirror.limit_mode, m.with_host(move |h| h.limit_mode)), (LimitMode::Migrate, LimitMode::Migrate));
        m.set_perm_rules(vec![], cx);
    });
    settle(&m, vcx);
}

//! Card #481: what the screens derive from a session is cached, and a change to the session shows in the next
//! derivation. One test per cache: it changes the session (or transcript, or band) and reads again.

use std::rc::Rc;

use super::{add_session, moe};

fn tool(id: &str, title: &str, diff: Option<(&str, &str, &str)>) -> serde_json::Value {
    let content = diff.map_or_else(|| serde_json::json!([]), |(p, o, n)| serde_json::json!([{"type": "diff", "path": p, "oldText": o, "newText": n}]));
    serde_json::json!({"sessionId": "s", "update": {"sessionUpdate": "tool_call", "toolCallId": id, "title": title, "kind": "edit", "status": "in_progress", "content": content}})
}

#[gpui::test]
fn the_review_follows_the_transcript_and_is_not_rebuilt_while_it_is_still(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "d481-review", "chat", "/w");
    m.update(vcx, |m, _| {
        let first = m.review(m.sessions().get(id).unwrap());
        assert!(first.is_empty());
        assert!(Rc::ptr_eq(&first, &m.review(m.sessions().get(id).unwrap())), "nothing changed: the same derivation");
        m.session_mut(id).unwrap().t.apply(&tool("1", "edit", Some(("/w/a.rs", "1", "2"))));
        let after = m.review(m.sessions().get(id).unwrap());
        assert_eq!(*after, vec![("a.rs".to_string(), 1, 1)], "a new tool shows in the next derivation");
        // A tool that grows in place (a second diff on the same item) changes the review though the item count does not.
        let sid = id;
        {
            let mut s = m.session_mut(sid).unwrap();
            if let Some(moe_core::Item::Tool(t)) = s.t.items.get_mut(0) {
                let d = t.diffs[0].clone();
                t.diffs.push(d);
            }
        }
        let grown = m.review(m.sessions().get(id).unwrap());
        assert_eq!(*grown, vec![("a.rs".to_string(), 2, 2)]);
        // The folder the paths are relative to is part of the key.
        m.session_mut(id).unwrap().cwd = "/w/sub".into();
        assert_eq!(m.review(m.sessions().get(id).unwrap())[0].0, "/w/a.rs");
    });
}

#[gpui::test]
fn the_subagent_list_follows_the_transcript(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "d481-agents", "chat", "/w");
    m.update(vcx, |m, _| {
        assert!(m.agent_tools(m.sessions().get(id).unwrap()).is_empty());
        m.session_mut(id).unwrap().t.apply(&tool("1", "Read file", None));
        let plain = m.agent_tools(m.sessions().get(id).unwrap());
        assert!(plain.is_empty());
        assert!(Rc::ptr_eq(&plain, &m.agent_tools(m.sessions().get(id).unwrap())));
        m.session_mut(id).unwrap().t.apply(&tool("2", "Agent: look around", None));
        assert_eq!(*m.agent_tools(m.sessions().get(id).unwrap()), vec![1]);
        // Rewinding to before it drops it again.
        m.session_mut(id).unwrap().t.items.truncate(1);
        assert!(m.agent_tools(m.sessions().get(id).unwrap()).is_empty());
    });
}

#[gpui::test]
fn the_chat_rows_follow_the_transcript(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "d481-rows", "chat", "/w");
    m.update(vcx, |m, _| {
        m.session_mut(id).unwrap().t.push_user("hi".into(), vec![]);
        let one = m.chat_rows(m.sessions().get(id).unwrap());
        assert_eq!(*one, vec![(0, 1)]);
        assert!(Rc::ptr_eq(&one, &m.chat_rows(m.sessions().get(id).unwrap())), "nothing changed: not walked again");
        m.session_mut(id).unwrap().t.apply(&tool("1", "Read", None));
        m.session_mut(id).unwrap().t.apply(&tool("2", "Read", None));
        assert_eq!(*m.chat_rows(m.sessions().get(id).unwrap()), vec![(0, 1), (1, 3)], "a run of tools is one row");
        m.session_mut(id).unwrap().t.items.truncate(1);
        assert_eq!(*m.chat_rows(m.sessions().get(id).unwrap()), vec![(0, 1)]);
    });
}

fn plugin_ui(tree: serde_json::Value) -> serde_json::Value {
    serde_json::json!({"sessionId": "s", "update": {"sessionUpdate": "plugin_ui", "tree": tree}})
}

#[gpui::test]
fn the_band_analysis_follows_the_payload(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "d481-band", "chat", "/w");
    let text = |t: &str| serde_json::json!({"type": "Text", "props": {}, "children": [t]});
    let btn = serde_json::json!({"type": "Button", "props": {}, "press": {"plugin": "p", "handle": 1}, "children": ["Go"]});
    let note = serde_json::json!({"type": "Box", "props": {"flexDirection": "row"}, "children": [text("copy"), btn]});
    let plain = serde_json::json!({"type": "Box", "props": {"flexDirection": "row"}, "children": [text("only copy")]});
    let md = serde_json::json!({"type": "Box", "props": {"flexDirection": "column"}, "children": [{"type": "Markdown", "children": ["# x"]}]});
    m.update(vcx, |m, _| {
        let band = |m: &crate::app::Moe| m.sessions().get(id).unwrap().transcript().above_prompt.clone().unwrap();
        m.session_mut(id).unwrap().t.apply(&plugin_ui(note.clone()));
        let (a, ia) = (band(m), m.band_info(&band(m)));
        assert!(ia.facts_of(&a).is_note && !ia.facts_of(&a).rich);
        // The agent repeats the payload: same pointer, the analysis is not redone.
        m.session_mut(id).unwrap().t.apply(&plugin_ui(note.clone()));
        assert!(Rc::ptr_eq(&ia, &m.band_info(&band(m))));
        // A different payload gets its own analysis.
        m.session_mut(id).unwrap().t.apply(&plugin_ui(plain.clone()));
        let (b, ib) = (band(m), m.band_info(&band(m)));
        assert!(!Rc::ptr_eq(&ia, &ib));
        assert!(!ib.facts_of(&b).is_note && ib.facts_of(&b).text_row);
        m.session_mut(id).unwrap().t.apply(&plugin_ui(md.clone()));
        let (c, ic) = (band(m), m.band_info(&band(m)));
        assert!(ic.facts_of(&c).rich && !ic.facts_of(&c).text_row);
        // Cleared and back: never the old analysis.
        m.session_mut(id).unwrap().t.apply(&plugin_ui(serde_json::Value::Null));
        assert!(m.sessions().get(id).unwrap().transcript().above_prompt.is_none());
    });
}

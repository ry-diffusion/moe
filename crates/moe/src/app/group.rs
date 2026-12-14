//! The group chat of the Chat tab (card #647). A message written there goes to a participant: the **Fujoshi** when nobody is called,
//! the **project** when "@Projeto A ..." names one (it joins this same chat; its agent is a session in its folder linked to the chat),
//! or nowhere, with a note in the chat, when the "@name" is no one's. The routing is `moe_host::participants::route`; the sessions
//! behind the participants are the Host's (`bot_reply.rs`, the path of #616 with the chat's participants instead of fixed bots).

use gpui::Context;
use moe_host::participants::{FUJOSHI_NAME, Mentionable, Route, route};

use super::*;

impl Moe {
    /// "Reply" on a message: the composer will quote it.
    pub(crate) fn start_reply(&mut self, to: moe_ui::group_chat::ReplyTo, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.reply_to = Some(to);
        self.composer.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// Opens, in the Code tab, the session that answers for `project` in chat `sid` (the same conversation the chat shows its answers from).
    pub(crate) fn open_participant_session(&mut self, sid: u64, project: &std::path::Path, cx: &mut Context<Self>) {
        let found = self.sessions().all().find(|s| s.parent() == Some(sid) && s.cwd() == project && !s.archived() && s.role() == "chat").map(moe_proto::SessionRead::id);
        if let Some(id) = found {
            self.select(id, cx);
        }
    }

    /// Whether the composer's message is for the group chat: the Chat tab is open (the chat on screen, or the empty one that starts a chat).
    pub(crate) fn writing_in_group(&self) -> bool {
        self.tab() == moe_ui::tab::MainTab::Chat
    }

    /// The projects a message may call, by the name the sidebar shows.
    pub(crate) fn mentionable(&self) -> Vec<Mentionable> {
        self.projects().iter().map(|p| Mentionable { path: p.clone(), name: self.project_name(p) }).collect()
    }

    /// "Talk in <chat>" (the composer's hint in the Chat tab); a chat with no name yet is "a new chat".
    pub(crate) fn group_placeholder(&self) -> String {
        let name = self.current().map(|s| s.display_title().to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| self.i18n.t("group-new-chat"));
        self.i18n.ta("group-placeholder", &[("name", name.into())])
    }

    /// The popup's "@" in the Chat tab: the participants a message may call (the projects first, the Fujoshi last) whose name starts with `q`.
    pub(crate) fn group_items(&self, q: &str) -> Vec<moe_core::Cmd> {
        let q = q.to_lowercase();
        let mut out: Vec<moe_core::Cmd> = self
            .mentionable()
            .into_iter()
            .filter(|m| m.name.to_lowercase().starts_with(&q))
            .map(|m| moe_core::Cmd { name: m.name, description: self.i18n.t("group-badge-project"), hint: String::new() })
            .collect();
        if FUJOSHI_NAME.to_lowercase().starts_with(&q) {
            out.push(moe_core::Cmd { name: FUJOSHI_NAME.into(), description: self.i18n.t("group-badge-fujoshi"), hint: String::new() });
        }
        out
    }

    /// What the "@" popup is showing: its mark, the query and, in the Chat tab, where the "@" is (a name with spaces runs to the end of the text).
    pub(crate) fn popup_of<'a>(&self, text: &'a str) -> Option<(char, &'a str, Option<usize>)> {
        if self.writing_in_group() {
            let mut names: Vec<String> = self.mentionable().into_iter().map(|m| m.name).collect();
            names.push(FUJOSHI_NAME.into());
            if let Some((at, q)) = crate::slash::group_query(text, &names) {
                return Some(('@', q, Some(at)));
            }
            // A "/" command still works there; a lone "@word" that is nobody's is plain text.
            return crate::slash::popup(text).filter(|(m, _)| *m == '/').map(|(m, q)| (m, q, None));
        }
        crate::slash::popup(text).map(|(m, q)| (m, q, None))
    }

    /// Sends `text` to the participant(s) it calls. The chat is the one on screen; from the empty chat it is started first (in the chats home).
    pub(crate) fn send_to_group(&mut self, text: String, cx: &mut Context<Self>) {
        // A reply that quotes a message: the quote rides at the top of the text; the routing reads what was written, and a reply to a
        // project with no "@" of its own goes to that project.
        let reply = self.reply_to.take();
        let ments = self.mentionable();
        let mut route = route(&text, &ments);
        if let (Route::Fujoshi(ask), Some(r)) = (&route, &reply)
            && let Some(path) = moe_host::participants::project_of(&r.author)
            && !text.trim_start().starts_with('@')
            && let Some(m) = ments.iter().find(|m| m.path == path)
        {
            route = Route::Projects(vec![moe_host::participants::ProjectAsk { path: m.path.clone(), name: m.name.clone(), ask: ask.clone() }]);
        }
        let text = match &reply {
            Some(r) => moe_ui::group_chat::with_quote(&moe_ui::group_chat::Quote { name: r.name.clone(), snippet: r.snippet.clone() }, &text),
            None => text,
        };
        let sid = if let Some(id) = self.current_id() {
            id
        } else {
            let cmd = moe_proto::Command::NewSession { title: None, prompt: None, agent: Some(self.agent.code().to_string()), cwd: self.new_chat_cwd().display().to_string(), model: None, effort: None, perm_mode: None };
            let Ok(started) = self.call::<moe_proto::SessionStarted>(cmd, cx) else { return };
            let Some(id) = self.sessions().by_key(&started.session_id).map(moe_proto::SessionRead::id) else { return };
            id
        };
        tracing::info!(sid, route = ?route_kind(&route), "group message");
        match route {
            Route::Fujoshi(ask) => self.door_bot_ask(sid, moe_host::bots::FUJOSHI.to_string(), text, ask),
            Route::Unknown(name) => {
                let note = self.i18n.ta("group-unknown", &[("name", name.into())]);
                self.door_group_note(sid, text, note);
            }
            Route::Projects(asks) => {
                if let Some(empty) = asks.iter().find(|a| a.ask.is_empty()) {
                    let note = self.i18n.ta("group-empty-ask", &[("name", empty.name.clone().into())]);
                    self.door_group_note(sid, text, note);
                } else {
                    let mut shown = Some(text);
                    for a in asks {
                        self.door_project_ask(sid, a.path, a.name, shown.take(), a.ask);
                    }
                }
            }
        }
        self.jump_to_latest(cx);
        cx.notify();
    }
}

fn route_kind(r: &Route) -> &'static str {
    match r {
        Route::Fujoshi(_) => "fujoshi",
        Route::Projects(_) => "projects",
        Route::Unknown(_) => "unknown",
    }
}

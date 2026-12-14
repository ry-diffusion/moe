//! The "/" popup of the composer: which commands it lists and how a choice is inserted.
//! The pure parts (trigger, filter, completion) are tested below; `impl Moe` wires them to the composer.

use gpui::{Context, Window};
use moe_core::Cmd;

use crate::app::Moe;

const MAX: usize = 10;

/// The text after the "/" being typed: the last word of the composer when it starts with "/" at the
/// start or after whitespace. `a/b` and paths like `/usr/bin` are not commands. (Cursor at the end:
/// the composer does not expose it, upgrade when it does.)
pub fn trigger(text: &str) -> Option<&str> {
    let word = text.rsplit(char::is_whitespace).next()?;
    let q = word.strip_prefix('/')?;
    (!q.contains('/')).then_some(q)
}

/// Which popup the composer's last word opens: '/' (commands) or '@' (project files), with its query.
/// An `@` mid-word (an email) opens nothing; the query of '@' may hold '/' (it is a path).
pub fn popup(text: &str) -> Option<(char, &str)> {
    if let Some(q) = trigger(text) {
        return Some(('/', q));
    }
    let word = text.rsplit(char::is_whitespace).next()?;
    word.strip_prefix('@').map(|q| ('@', q))
}

/// Commands matching `q`: names that start with it first, then names that contain it, then
/// names holding its letters in order (fuzzy).
pub fn filter<'a>(cmds: &'a [Cmd], q: &str) -> Vec<&'a Cmd> {
    let q = q.to_lowercase();
    let rank = |c: &Cmd| {
        let n = c.name.to_lowercase();
        if n.starts_with(&q) {
            Some(0)
        } else if n.contains(&q) {
            Some(1)
        } else {
            let mut it = n.chars();
            q.chars().all(|ch| it.any(|x| x == ch)).then_some(2)
        }
    };
    let mut hits: Vec<(u8, &Cmd)> = cmds.iter().filter_map(|c| rank(c).map(|r| (r, c))).collect();
    hits.sort_by_key(|(r, _)| *r); // stable: the agent's order within a rank
    hits.into_iter().map(|(_, c)| c).take(MAX).collect()
}

/// The composer text after choosing `name`: its "/word" (or "@word" for `mark` '@') becomes "/name " (the cursor lands after the space).
pub fn complete(text: &str, mark: char, name: &str) -> String {
    let start = text.rfind(char::is_whitespace).map_or(0, |i| i + text[i..].chars().next().map_or(1, char::len_utf8));
    format!("{}{mark}{name} ", &text[..start])
}

/// Moe's own commands first, then the agent's without the ones Moe already has.
pub fn with_builtin(own: Vec<Cmd>, agent: &[Cmd]) -> Vec<Cmd> {
    let mut all = own;
    for c in agent {
        if !all.iter().any(|o| o.name == c.name) {
            all.push(c.clone());
        }
    }
    all
}

/// Moe's own slash commands: they never reach the agent. One table feeds both the popup and
/// `moe_command`, so a new command is one row here and one `MoeCmd` arm in `submit_message`.
pub const MOE_COMMANDS: [(&str, &str, &str); 3] = [
    ("clear", "cmd-clear", ""),
    ("remember", "cmd-remember", "[rule]"),
    ("map", "cmd-map", ""),
];

#[derive(Debug, PartialEq, Eq)]
pub enum MoeCmd {
    Clear,
    /// The rule text after `/remember`, trimmed (empty = usage hint).
    Remember(String),
    Map,
}

/// `Some` when the (trimmed) composer text is one of Moe's own commands.
pub fn moe_command(text: &str) -> Option<MoeCmd> {
    match text {
        "/clear" => Some(MoeCmd::Clear),
        "/map" => Some(MoeCmd::Map),
        "/remember" => Some(MoeCmd::Remember(String::new())),
        _ => text.strip_prefix("/remember ").map(|r| MoeCmd::Remember(r.trim().to_string())),
    }
}

impl Moe {
    /// What the popup lists now; empty when it is closed.
    pub fn slash_items(&self, cx: &gpui::App) -> Vec<Cmd> {
        if !self.slash_open {
            return vec![];
        }
        let text = self.composer.read(cx).value().to_string();
        let Some((mark, q)) = popup(&text) else { return vec![] };
        if mark == '@' {
            // The bots come first and need no listing; the files wait for theirs (card #616).
            let cached = self.mention_cache.get(&self.mention_dir());
            return crate::mention::items(self.door_bots(), cached.map_or(&[][..], |(_, f)| f.as_slice()), q, &self.i18n.t("bot-badge"));
        }
        // /clear, /remember, and /map work on the whole composer input, so they are offered when "/" starts it.
        let own = if text.starts_with('/') {
            MOE_COMMANDS
                .iter()
                .map(|&(name, key, hint)| Cmd { name: name.into(), description: self.i18n.t(key), hint: hint.into() })
                .collect()
        } else {
            vec![]
        };
        let all = with_builtin(own, self.cur().map_or(&[][..], |s| &s.t.commands));
        filter(&all, q).into_iter().cloned().collect()
    }

    /// Runs `f` and swallows the key when the popup is showing; otherwise the composer gets it.
    pub fn slash_key(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Self, &mut Context<Self>)) {
        if self.slash_items(cx).is_empty() {
            return;
        }
        f(self, cx);
        cx.stop_propagation();
    }

    /// Moves the highlighted row by `d`, wrapping.
    pub fn slash_move(&mut self, d: isize, cx: &mut Context<Self>) {
        let n = self.slash_items(cx).len() as isize;
        if n > 0 {
            self.slash_sel = (self.slash_sel as isize + d).rem_euclid(n) as usize;
            cx.notify();
        }
    }

    /// Inserts the chosen row like any command; /clear needs its own Enter (it ends the session for good).
    pub fn slash_pick(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.slash_items(cx).into_iter().nth(idx) else { return };
        let text = self.composer.read(cx).value().to_string();
        let mark = popup(&text).map_or('/', |(m, _)| m);
        let value = complete(&text, mark, &c.name);
        self.slash_open = false;
        self.composer.update(cx, |s, cx| {
            crate::app::fill_composer(s, value, window, cx);
        });
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(n: &str) -> Cmd {
        Cmd { name: n.into(), ..Cmd::default() }
    }

    #[test]
    fn moe_command_covers_every_own_command() {
        assert_eq!(moe_command("/clear"), Some(MoeCmd::Clear));
        assert_eq!(moe_command("/map"), Some(MoeCmd::Map));
        assert_eq!(moe_command("/remember"), Some(MoeCmd::Remember(String::new())));
        assert_eq!(moe_command("/remember  use tabs "), Some(MoeCmd::Remember("use tabs".into())));
        // Not Moe's: they go to the agent.
        for t in ["/clearx", "/clear now", "/maps", "/map x", "/rememberx", "/compact", "clear", "hello /clear", ""] {
            assert_eq!(moe_command(t), None, "{t:?}");
        }
        // Every command the popup lists is recognised by the parser.
        for (name, _, _) in MOE_COMMANDS {
            assert!(moe_command(&format!("/{name}")).is_some(), "/{name} is listed but not parsed");
        }
    }

    #[test]
    fn trigger_at_start_or_after_whitespace_only() {
        assert_eq!(trigger("/"), Some(""));
        assert_eq!(trigger("/rev"), Some("rev"));
        assert_eq!(trigger("fix this /rev"), Some("rev"));
        assert_eq!(trigger("a\n/x"), Some("x"));
        assert_eq!(trigger("a/b"), None);
        assert_eq!(trigger("see src/main.rs"), None);
        assert_eq!(trigger("/usr/bin"), None);
        assert_eq!(trigger("/rev now"), None);
        assert_eq!(trigger("hello"), None);
        assert_eq!(trigger(""), None);
    }

    #[test]
    fn popup_picks_slash_or_at_and_ignores_emails() {
        assert_eq!(popup("/rev"), Some(('/', "rev")));
        assert_eq!(popup("@"), Some(('@', "")));
        assert_eq!(popup("look at @src/ma"), Some(('@', "src/ma")));
        assert_eq!(popup("a\n@x"), Some(('@', "x")));
        assert_eq!(popup("a@b.com"), None);
        assert_eq!(popup("mail a@"), None);
        assert_eq!(popup("@src/a now"), None);
    }

    #[test]
    fn complete_mention() {
        assert_eq!(complete("see @sr", '@', "src/main.rs"), "see @src/main.rs ");
    }

    #[test]
    fn filter_ranks_prefix_then_contains_then_fuzzy() {
        let cmds = [cmd("code-review"), cmd("review"), cmd("compact"), cmd("clear")];
        let names = |q| filter(&cmds, q).iter().map(|c| c.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(""), ["code-review", "review", "compact", "clear"]);
        assert_eq!(names("rev"), ["review", "code-review"]);
        assert_eq!(names("cpt"), ["compact"]);
        assert_eq!(names("REV"), ["review", "code-review"]);
        assert_eq!(names("zzz"), [] as [std::string::String; 0]);
    }

    #[test]
    fn complete_replaces_only_the_last_word() {
        assert_eq!(complete("/re", '/', "review"), "/review ");
        assert_eq!(complete("fix /re", '/', "review"), "fix /review ");
        assert_eq!(complete("a\n/", '/', "x"), "a\n/x ");
    }

    #[test]
    fn builtin_wins_over_the_agents_same_name() {
        let own = vec![Cmd { name: "clear".into(), description: "mine".into(), hint: String::new() }];
        let all = with_builtin(own, &[cmd("clear"), cmd("init")]);
        assert_eq!(all.iter().map(|c| (c.name.as_str(), c.description.as_str())).collect::<Vec<_>>(), [("clear", "mine"), ("init", "")]);
    }
}

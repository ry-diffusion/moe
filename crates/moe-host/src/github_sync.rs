//! The rounds of the board on GitHub (card MOE-1160, ADR 0146), off the Host's actor: read there, decide ([`crate::github::plan`]), change the
//! cards, then write there. The same reading and the same decision make the dry run. A card changes through the functions the board uses.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use moe_core::private;
use moe_db::{CardEdit, GithubRow, LANES};
use moe_i18n::I18n;
use moe_proto::{ErrorCode, GithubBoard, GithubPreview, GithubStatus, ProtoError, Reason};
use serde_json::{Value, json};

use crate::actor::HostHandle;
use crate::client_write::refuse;
use crate::github::{self, Api, CardPlan, Plan, ProjectIds, Rules, Seen, State, URGENT, backoff, body_of, graphql, label, shown};
use crate::host::Host;
use crate::store;

/// Issues a round creates at most: with its Project item each is three writes, and GitHub takes about 80 a minute.
const CREATES: usize = 10;

/// Cards in a row that GitHub refuses before the round gives up: it is not about the cards then.
const FAILURES: usize = 3;

pub struct GithubSync {
    /// `None`: the `gh` on the PATH. A test gives its own GitHub; without one, no test build reaches the real one.
    pub api: Option<Arc<Api>>,
    /// The user's private words (`moe_core::private::words`), kept out of every repository.
    pub words: PathBuf,
    busy: bool,
    /// The settings are being changed: the round in flight ends after the card it is on.
    stop: Arc<AtomicBool>,
}

impl Default for GithubSync {
    fn default() -> Self {
        Self { api: None, words: moe_db::data_dir().join("private-words.txt"), busy: false, stop: Arc::default() }
    }
}

impl GithubSync {
    fn api(&self) -> Result<Arc<Api>, String> {
        if let Some(api) = &self.api {
            return Ok(api.clone());
        }
        if crate::IN_MEMORY_STORE || cfg!(test) {
            return Err("a test has no GitHub".into());
        }
        let program = moe_acp::which("gh").ok_or("gh is not installed; install GitHub CLI and run gh auth login")?;
        Ok(Arc::new(github::gh(program)))
    }
}

/// What a round needs from the Host.
struct Context {
    api: Result<Arc<Api>, String>,
    words: PathBuf,
    i: I18n,
    base: Option<String>,
    dir: PathBuf,
    stop: Arc<AtomicBool>,
}

/// Said of a repository that is not the one of the project's own folder, in case everybody reads it (card MOE-1419): the titles of a private
/// project were once public, in the repository of another.
async fn elsewhere(cx: &Context, repo: &str) -> Option<String> {
    let dir = cx.dir.clone();
    let url = smol::unblock(move || crate::changes::git_out(&dir, &["remote", "get-url", "origin"])).await;
    let own = url.trim().rsplit_once("github.com").map(|(_, r)| r.trim_start_matches([':', '/']).trim_end_matches('/').trim_end_matches(".git"));
    (!own.is_some_and(|own| own.eq_ignore_ascii_case(repo))).then(|| cx.i.ta("gh-set-elsewhere", &[("repo", repo.into())]))
}

fn json_of(v: &impl serde::Serialize) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn parse<T: serde::de::DeserializeOwned + Default>(text: &str) -> T {
    serde_json::from_str(text).unwrap_or_default()
}

impl Host {
    /// Runs the rounds that are due, one project after the other. A call while they run does nothing: the next tick sees what changed.
    pub fn github_tick(&mut self) {
        let Some(me) = self.mailbox.clone().filter(|_| !self.github.busy) else { return };
        self.github.busy = true;
        self.runtime
            .spawn(async move {
                let rows = store::call("github boards", |db| db.github_boards()).await.unwrap_or_default();
                for row in rows {
                    let (board, state): (GithubBoard, State) = (parse(&row.config), parse(&row.state));
                    if board.on && state.retry_at <= moe_db::now() {
                        live_round(&me, row.project, board, state).await;
                    }
                }
                me.post_named("github_idle", |h| h.github.busy = false);
            })
            .detach();
    }

    pub fn github_busy(&self) -> bool {
        self.github.busy
    }

    /// `None` when the project left the list: nothing of it is published any more.
    fn github_context(&self, project: &str) -> Option<Context> {
        let dir = self.projects.iter().find(|p| crate::orchestra::project_key(p) == project)?;
        Some(Context { api: self.github.api(), words: self.github.words.clone(), i: I18n::new(self.i18n.lang), base: crate::orchestra::base_branch(dir), dir: dir.clone(), stop: self.github.stop.clone() })
    }

    /// The keys of the sessions that are working now.
    fn github_working(&self) -> HashSet<String> {
        self.sessions.iter().filter(|s| s.working()).map(|s| s.key.clone()).collect()
    }

    /// Whether the card is still the one the plan saw, and free to change.
    fn github_unchanged(&self, seen: &moe_db::Card) -> bool {
        let same = |c: moe_db::Card| (&c.lane, &c.title, &c.spec, c.urgent, &c.session_key, &c.person) == (&seen.lane, &seen.title, &seen.spec, seen.urgent, &seen.session_key, &seen.person);
        !self.is_integrating(seen.id) && !github::in_hand(seen, &self.github_working()) && self.cached_card(seen.id).is_some_and(same)
    }
}

async fn context(me: &HostHandle, project: &str) -> Option<Context> {
    let key = project.to_string();
    me.call_async("github_context", move |h| h.github_context(&key)).await.flatten()
}

/// The list must be there: without it, "nothing private was found" would mean nothing.
fn read_words(file: &std::path::Path) -> Result<Vec<String>, String> {
    std::fs::read_to_string(file).map(|t| private::words(&t)).map_err(|e| format!("the list of private words cannot be read ({}): {e}", file.display()))
}

/// Reads GitHub and decides. Writes nothing.
async fn decide(me: &HostHandle, cx: &Context, project: &str, board: &GithubBoard, state: &State) -> Result<(Plan, github::Remote), String> {
    let words = read_words(&cx.words)?;
    let (api, repo, base, st) = (cx.api.clone()?, board.repo.clone(), cx.base.clone(), state.clone());
    let no = elsewhere(cx, &repo).await;
    let remote = smol::unblock(move || github::read(&*api, &repo, base.as_deref(), &st, no.as_deref())).await?;
    let working = me.call_async("github_working", |h| h.github_working()).await.ok_or("the host is not answering")?;
    let (key, board, lang) = (project.to_string(), board.clone(), cx.i.lang);
    store::call("github plan", move |db| {
        let i = I18n::new(lang);
        let rules = Rules { board: &board, words: &words, working: &working, i: &i, now: moe_db::now() };
        github::plan(db, &key, &rules, &remote).map(|p| (p, remote))
    })
    .await
    .ok_or_else(|| "the board could not be read".to_string())
}

async fn live_round(me: &HostHandle, project: String, board: GithubBoard, mut state: State) {
    let Some(cx) = context(me, &project).await else { return };
    let r = round(me, &cx, &project, &board, &mut state).await;
    match r {
        Ok(()) => (state.synced_at, state.problem, state.fails, state.retry_at) = (Some(moe_db::now()), None, 0, 0),
        Err(e) => {
            state.fails += 1;
            state.retry_at = moe_db::now() + backoff(state.fails);
            tracing::warn!(project, fails = state.fails, error = %e, "GitHub round failed");
            state.problem = Some(e);
        }
    }
    store::call("github state", move |db| db.set_github_state(&project, &json_of(&state))).await;
}

async fn round(me: &HostHandle, cx: &Context, project: &str, board: &GithubBoard, state: &mut State) -> Result<(), String> {
    if state.pulls == 0 {
        state.pulls = moe_db::now();
    }
    let ready = state.project.as_ref().is_some_and(|p| !p.options.is_empty() && board.number.is_none_or(|n| n == p.number));
    if !ready {
        read_words(&cx.words)?;
        let key = project.to_string();
        let code = store::call("project code", move |db| db.ensure_project_code(&key)).await.unwrap_or_default();
        let (api, b, mut st) = (cx.api.clone()?, board.clone(), state.clone());
        let no = elsewhere(cx, &b.repo).await;
        let (st, r) = smol::unblock(move || { let r = find_or_make_project(&*api, &b, &code, &mut st, no.as_deref()); (st, r) }).await;
        *state = st;
        r?;
    }
    let (plan, remote) = decide(me, cx, project, board, state).await?;
    let ids = Arc::new(state.project.clone().unwrap_or_default());
    for stranger in &plan.strangers {
        tracing::info!(project, "{stranger}");
    }
    for issue in &plan.new {
        let ((new, seen), number, key) = (github::card_of(project, issue), issue.number, project.to_string());
        let Some(card) = store::call("card of an issue", move |db| db.add_card_of_issue(&new, number, &json_of(&seen))).await else { return Err(format!("issue {number} did not become a card")) };
        tracing::info!(card = card.id, issue = number, "card made from a GitHub issue");
        me.post_named("github_card", move |h| {
            h.board_dirty();
            h.notify_coordinator(std::path::Path::new(&key), format!("card {} \"{}\" came from GitHub issue {number}", card.code(), card.title), false);
        });
    }
    // First what comes, all of it: only then may the next round start after it.
    let mut out = vec![];
    let mut all = true;
    for p in plan.cards {
        if apply(me, &p).await { out.push(p) } else { all = false }
    }
    if all {
        (state.since, state.pulls) = (remote.since, remote.pulls_until);
    }
    let (mut created, mut failed) = (0, 0);
    for p in out {
        if p.push == github::Push::default() || (p.push.create && created == CREATES) {
            continue;
        }
        if cx.stop.load(Ordering::Relaxed) {
            break;
        }
        created += usize::from(p.push.create);
        match publish(cx, &board.repo, &ids, p).await? {
            None => failed = 0,
            Some(_) => failed += 1,
        }
        if failed == FAILURES {
            return Err("GitHub refused several cards in a row; their logs say why".into());
        }
    }
    Ok(())
}

/// Changes the card as GitHub asks and saves what both sides agree on. False when the card changed since the plan: the next round looks again.
async fn apply(me: &HostHandle, p: &CardPlan) -> bool {
    let id = p.card.id;
    if p.changes_card() {
        let card = p.card.clone();
        if me.call_async("github_unchanged", move |h| h.github_unchanged(&card)).await != Some(true) {
            tracing::debug!(card = id, "the card changed while GitHub was read; next round");
            return false;
        }
        // The person first: what follows a move asks whether one has the card.
        if let Some(person) = p.person.clone() {
            let Some(card) = store::call("card person", move |db| db.set_card_person(id, person.as_deref())).await else { return false };
            me.post_named("github_person", move |h| h.card_edited(card));
        }
        if p.edit != CardEdit::default() {
            let edit = p.edit.clone();
            let Some(card) = store::call("edit from GitHub", move |db| db.edit_card(id, &edit)).await else { return false };
            me.post_named("github_edit", move |h| h.card_edited(card));
        }
        if let Some((lane, note)) = p.lane.clone() {
            let moved = me.call_async("github_move", move |h| h.move_card_planned(id, &lane, Some(&note)).map(|m| { h.park_card_moved(m); h.autopilot_soon(); })).await;
            if let Some(Err(e)) = moved {
                store::log_card("github note", id, "note", &format!("GitHub: {e}"));
            }
        }
    }
    let said = p.lane.as_ref().map(|(_, note)| note);
    for note in p.took.iter().chain(&p.held).filter(|n| Some(*n) != said) {
        store::log_card("github note", id, "note", note);
    }
    p.seen == p.before || save(id, p.card.issue, &p.seen).await
}

async fn save(card: i64, issue: Option<i64>, seen: &Seen) -> bool {
    let seen = json_of(seen);
    store::call("github card", move |db| db.set_github_seen(card, issue, &seen)).await.is_some()
}

/// Sends one card's changes. What GitHub took is saved even when the rest failed. `Some` is what went wrong with this card.
async fn publish(cx: &Context, repo: &str, ids: &Arc<ProjectIds>, p: CardPlan) -> Result<Option<String>, String> {
    let (id, mut issue, mut seen, push, publishes) = (p.card.id, p.card.issue, p.seen, Arc::new(p.push), p.publishes);
    let mut result = Ok(());
    if push.create {
        let (api, path, push2, mut s) = (cx.api.clone()?, format!("repos/{repo}/issues"), push.clone(), seen.clone());
        let (s, r) = smol::unblock(move || { let r = create(&*api, &path, &push2, &mut s, publishes); (s, r) }).await;
        match r {
            // Before anything else: this number is what keeps the card from getting a second issue.
            Ok(number) => {
                (issue, seen) = (Some(number), s);
                if !save(id, issue, &seen).await {
                    return Err(format!("the number of issue {number} could not be saved"));
                }
                tracing::info!(card = id, issue = number, "issue created");
            }
            Err(e) => result = Err(e),
        }
    }
    if let (Ok(()), Some(number)) = (&result, issue) {
        let (api, repo, ids, mut s) = (cx.api.clone()?, repo.to_string(), ids.clone(), seen.clone());
        (seen, result) = smol::unblock(move || { let r = update(&*api, &repo, number, &ids, &push, &mut s, publishes); (s, r) }).await;
    }
    let error = result.err();
    match &error {
        None => (seen.fails, seen.retry_at, seen.error) = (0, 0, String::new()),
        Some(e) => {
            seen.fails += 1;
            let wait = backoff(seen.fails);
            seen.retry_at = moe_db::now() + wait;
            tracing::warn!(card = id, fails = seen.fails, error = %e, "the card did not go to GitHub");
            if seen.error != *e {
                store::log_card("github note", id, "note", &cx.i.ta("gh-failed", &[("error", e.clone().into()), ("wait", wait.into())]));
                seen.error.clone_from(e);
            }
        }
    }
    if !save(id, issue, &seen).await {
        return Err("what GitHub took could not be saved".into());
    }
    Ok(error)
}

fn create(api: &Api, path: &str, push: &github::Push, seen: &mut Seen, publishes: bool) -> Result<i64, String> {
    let (title, (head, text)) = (push.title.clone().unwrap_or_default(), push.body.clone().unwrap_or_default());
    let mut labels: Vec<String> = push.label.iter().map(|l| label(l)).collect();
    if push.urgent == Some(true) {
        labels.push(URGENT.into());
    }
    let v = api("POST", path, &json!({"title": title, "body": body_of(&head, &text), "labels": labels}))?;
    let number = v["number"].as_i64().ok_or("GitHub returned no issue number")?;
    seen.node = v["node_id"].as_str().unwrap_or_default().into();
    (seen.title, seen.head, seen.text, seen.published) = (title, head, text, publishes);
    seen.labels = push.label.iter().cloned().collect();
    seen.urgent = push.urgent == Some(true);
    Ok(number)
}

/// Sends what is still different; `seen` keeps up with each write that worked.
fn update(api: &Api, repo: &str, number: i64, ids: &ProjectIds, push: &github::Push, seen: &mut Seen, publishes: bool) -> Result<(), String> {
    let path = format!("repos/{repo}/issues/{number}");
    let mut patch = json!({});
    if !push.create {
        if let Some(t) = &push.title {
            patch["title"] = json!(t);
        }
        if let Some((head, text)) = &push.body {
            patch["body"] = json!(body_of(head, text));
        }
        match push.closed {
            Some(true) => (patch["state"], patch["state_reason"]) = (json!("closed"), json!(if seen.not_planned { "not_planned" } else { "completed" })),
            Some(false) => patch["state"] = json!("open"),
            None => {}
        }
    }
    if patch != json!({}) {
        api("PATCH", &path, &patch)?;
        seen.title = push.title.clone().unwrap_or_else(|| seen.title.clone());
        if let Some((head, text)) = push.body.clone() {
            (seen.head, seen.text, seen.published) = (head, text, publishes);
        }
        seen.closed = push.closed.unwrap_or(seen.closed);
    }
    let mut on: Vec<String> = push.label.iter().filter(|l| !seen.labels.contains(l)).map(|l| label(l)).collect();
    on.extend((push.urgent == Some(true) && !seen.urgent).then(|| URGENT.to_string()));
    if !on.is_empty() {
        api("POST", &format!("{path}/labels"), &json!({"labels": on}))?;
        seen.labels.extend(push.label.iter().filter(|l| on.contains(&label(l))).cloned());
        seen.urgent |= push.urgent == Some(true);
    }
    let unlabel = |name: &str| match api("DELETE", &format!("{path}/labels/{}", name.replace(':', "%3A")), &json!({})) {
        // Somebody took it off first.
        Err(e) if e.contains("404") => Ok(Value::Null),
        r => r,
    };
    for l in &push.unlabel {
        unlabel(&label(l))?;
        seen.labels.retain(|x| x != l);
    }
    if push.urgent == Some(false) {
        unlabel(URGENT)?;
        seen.urgent = false;
    }
    if let Some(lane) = &push.column {
        let option = ids.options.get(lane).ok_or("the GitHub Project has no column for the lane")?;
        if seen.item.is_none() {
            let q = "mutation($p:ID!,$c:ID!){addProjectV2ItemById(input:{projectId:$p,contentId:$c}){item{id}}}";
            let v = graphql(api, q, json!({"p": ids.id, "c": seen.node}))?;
            seen.item = v["addProjectV2ItemById"]["item"]["id"].as_str().map(str::to_string);
        }
        let q = "mutation($p:ID!,$i:ID!,$f:ID!,$o:String!){updateProjectV2ItemFieldValue(input:{projectId:$p,itemId:$i,fieldId:$f,value:{singleSelectOptionId:$o}}){projectV2Item{id}}}";
        graphql(api, q, json!({"p": ids.id, "i": seen.item, "f": ids.field, "o": option}))?;
        seen.column = Some(lane.clone());
    }
    Ok(())
}

// ---- the GitHub Project --------------------------------------------------------------------------

const STATUS: &str = "id number field(name:\"Status\"){... on ProjectV2SingleSelectField{id options{id name}}}";
const COLORS: [&str; LANES.len()] = ["GRAY", "BLUE", "PURPLE", "RED", "YELLOW", "ORANGE", "GREEN"];

fn project_ids(v: &Value) -> ProjectIds {
    let field = &v["field"];
    let options = field["options"].as_array().into_iter().flatten().filter_map(|o| Some((github::lane_named(o["name"].as_str()?)?.to_string(), o["id"].as_str()?.to_string()))).collect();
    let id = |v: &Value| v["id"].as_str().unwrap_or_default().to_string();
    ProjectIds { id: id(v), number: v["number"].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or_default(), field: id(field), options }
}

/// The Project the user named, as it is. Reads only.
fn find_project(api: &Api, repo: &str, number: u32) -> Result<ProjectIds, String> {
    let (owner, name) = repo.split_once('/').unwrap_or_default();
    let q = format!("query($owner:String!,$name:String!,$n:Int!){{repository(owner:$owner,name:$name){{owner{{... on ProjectV2Owner{{projectV2(number:$n){{{STATUS}}}}}}}}}}}");
    let v = graphql(api, &q, json!({"owner": owner, "name": name, "n": number}))?;
    let p = project_ids(&v["repository"]["owner"]["projectV2"]);
    if p.id.is_empty() {
        return Err(format!("{owner} has no GitHub Project {number}"));
    }
    if let Some(l) = LANES.iter().find(|l| !p.options.contains_key(**l)) {
        // Adding them would replace the whole list there, and items could lose their column.
        return Err(format!("the Status of GitHub Project {number} has no column {}; leave the number empty and Moe makes a Project", shown(l)));
    }
    Ok(p)
}

/// Sets `state.project`. Its id is there as soon as the Project exists, so a failure half way does not make another.
fn find_or_make_project(api: &Api, board: &GithubBoard, code: &str, state: &mut State, elsewhere: Option<&str>) -> Result<(), String> {
    if let Some(n) = board.number.filter(|n| state.project.as_ref().is_none_or(|p| p.number != *n)) {
        state.project = Some(find_project(api, &board.repo, n)?);
        return Ok(());
    }
    if state.project.is_none() {
        let (owner, name) = board.repo.split_once('/').unwrap_or_default();
        let v = graphql(api, "query($owner:String!,$name:String!){repository(owner:$owner,name:$name){id isPrivate owner{id}}}", json!({"owner": owner, "name": name}))?;
        let q = format!("mutation($o:ID!,$r:ID!,$t:String!){{createProjectV2(input:{{ownerId:$o,repositoryId:$r,title:$t}}){{projectV2{{{STATUS}}}}}}}");
        let r = &v["repository"];
        github::closed_to_others(r, elsewhere)?;
        let made = graphql(api, &q, json!({"o": r["owner"]["id"], "r": r["id"], "t": format!("Moe {code}")}))?;
        // Its first columns are GitHub's own, not the lanes.
        let made = ProjectIds { options: Default::default(), ..project_ids(&made["createProjectV2"]["projectV2"]) };
        if made.id.is_empty() {
            return Err("GitHub returned no Project".into());
        }
        tracing::info!(number = made.number, "GitHub Project created");
        state.project = Some(made);
    }
    let Some(p) = state.project.as_mut() else { return Ok(()) };
    let columns: Vec<Value> = LANES.iter().zip(COLORS).map(|(l, c)| json!({"name": shown(l), "color": c, "description": ""})).collect();
    let q = "mutation($f:ID!,$o:[ProjectV2SingleSelectFieldOptionInput!]){updateProjectV2Field(input:{fieldId:$f,singleSelectOptions:$o}){projectV2Field{... on ProjectV2SingleSelectField{id options{id name}}}}}";
    let v = graphql(api, q, json!({"f": p.field, "o": columns}))?;
    p.options = project_ids(&json!({"field": v["updateProjectV2Field"]["projectV2Field"]})).options;
    if p.options.len() == LANES.len() { Ok(()) } else { p.options.clear(); Err("GitHub did not take the columns of the Project".into()) }
}

// ---- the commands --------------------------------------------------------------------------------------

fn closing() -> ProtoError {
    ProtoError::new(ErrorCode::Internal, "the host is not answering")
}

async fn saved_row(project: &str) -> Result<GithubRow, ProtoError> {
    let rows = store::call("github boards", |db| db.github_boards()).await.ok_or_else(closing)?;
    Ok(rows.into_iter().find(|r| r.project == project).unwrap_or_default())
}

pub(crate) async fn status(project: &str) -> Result<GithubStatus, ProtoError> {
    let row = saved_row(project).await?;
    let (mut board, state): (GithubBoard, State) = (parse(&row.config), parse(&row.state));
    board.number = board.number.or(state.project.map(|p| p.number));
    Ok(GithubStatus { board, synced_at: state.synced_at, problem: state.problem })
}

/// The dry run, on the choices as they are saved.
pub(crate) async fn preview(me: &HostHandle, project: &str) -> Result<GithubPreview, ProtoError> {
    let row = saved_row(project).await?;
    let (board, mut state): (GithubBoard, State) = (parse(&row.config), parse(&row.state));
    if board.repo.is_empty() {
        return Err(refuse(ErrorCode::BadRequest, Reason::RepositoryInvalid, "the project has no repository yet"));
    }
    let failed = |e: String| refuse(ErrorCode::NotAvailable, Reason::GithubFailed, e);
    let cx = context(me, project).await.ok_or_else(closing)?;
    read_words(&cx.words).map_err(|e| refuse(ErrorCode::Conflict, Reason::PrivateListMissing, e))?;
    if state.pulls == 0 {
        state.pulls = moe_db::now();
    }
    if let Some(n) = board.number.filter(|n| state.project.as_ref().is_none_or(|p| p.number != *n)) {
        let (api, repo) = (cx.api.clone().map_err(failed)?, board.repo.clone());
        state.project = Some(smol::unblock(move || find_project(&*api, &repo, n)).await.map_err(failed)?);
    }
    let (plan, _) = decide(me, &cx, project, &board, &state).await.map_err(failed)?;
    Ok(github::preview(&plan, &cx.i, state.project.is_none()))
}

/// Checks and saves the choices, between two rounds.
pub(crate) async fn set_board(me: &HostHandle, project: &str, mut board: GithubBoard) -> Result<(), ProtoError> {
    board.repo = board.repo.trim().trim_start_matches("https://github.com/").trim_end_matches('/').to_string();
    if crate::watchers::Target::github_pr(&board.repo, 1).is_err() && (board.on || !board.repo.is_empty()) {
        return Err(refuse(ErrorCode::BadRequest, Reason::RepositoryInvalid, "the repository is written owner/repo"));
    }
    board.people = board.people.iter().map(|p| p.trim().trim_start_matches('@').to_string()).filter(|p| !p.is_empty()).collect();
    if let Some(bad) = board.people.iter().find(|p| p.len() > 39 || !p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
        return Err(refuse(ErrorCode::BadRequest, Reason::PersonInvalid, format!("{bad:?} is not a GitHub login")));
    }
    if board.on {
        let words = me.call_async("github_words", |h| h.github.words.clone()).await.ok_or_else(closing)?;
        read_words(&words).map_err(|e| refuse(ErrorCode::Conflict, Reason::PrivateListMissing, e))?;
    }
    // A round in flight would save the ids of the old repository after they were forgotten.
    let mut waited = 0;
    let stop = me.call_async("github_stop", |h| h.github.stop.clone()).await.ok_or_else(closing)?;
    stop.store(true, Ordering::Relaxed);
    while me.call_async("github_take", |h| !std::mem::replace(&mut h.github.busy, true)).await != Some(true) {
        waited += 1;
        if waited > 600 {
            stop.store(false, Ordering::Relaxed);
            return Err(refuse(ErrorCode::Conflict, Reason::Refused, "a round with GitHub is still running; try again in a moment"));
        }
        smol::Timer::after(Duration::from_millis(100)).await;
    }
    let (key, on) = (project.to_string(), board.on);
    let freed = store::call("github settings", move |db| {
        let row = db.github_boards()?.into_iter().find(|r| r.project == key).unwrap_or_default();
        let (was, mut state): (GithubBoard, State) = (parse(&row.config), parse(&row.state));
        // Whoever had a card has it by an issue that is not looked at any more.
        let other = !was.repo.eq_ignore_ascii_case(&board.repo);
        let freed = if other || !board.on { db.clear_card_people(&key)? } else { vec![] };
        if other {
            db.forget_github(&key)?;
            state = State::default();
        }
        (state.fails, state.retry_at, state.problem) = (0, 0, None);
        db.set_github_state(&key, &json_of(&state))?;
        db.set_github_config(&key, &json_of(&board))?;
        freed.iter().map(|c| db.card(c.id)).collect::<Result<Vec<_>, _>>()
    })
    .await;
    stop.store(false, Ordering::Relaxed);
    let done = freed.is_some();
    me.post_named("github_settings", move |h| {
        h.github.busy = false;
        freed.unwrap_or_default().into_iter().for_each(|c| h.card_edited(c));
        h.board_dirty();
        if on {
            h.github_tick();
        }
    });
    tracing::info!(project, on, "board on GitHub: settings saved");
    done.then_some(()).ok_or_else(closing)
}

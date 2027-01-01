//! The board on GitHub (card MOE-1160, ADR 0146): what is read there, and what a round does about it. [`plan`] decides everything from what
//! both sides say now and what they last agreed on ([`Seen`]); it writes nothing, so the dry run is the same decision without the
//! [round](crate::github_sync) that carries it out.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use moe_core::private::{self, Private};
use moe_db::{Card, CardEdit, Db, LANES};
use moe_i18n::I18n;
use moe_proto::{GithubBoard, GithubPreview};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// One call of GitHub's API: method, path, body. A test answers it itself.
pub type Api = dyn Fn(&str, &str, &Value) -> Result<Value, String> + Send + Sync;

/// GitHub through the `gh` the user logged in. The body goes by stdin, never on a command line, and the token stays with `gh`.
pub fn gh(program: PathBuf) -> impl Fn(&str, &str, &Value) -> Result<Value, String> + Send + Sync {
    move |method, path, body| {
        let mut command = Command::new(&program);
        command.args(["api", "--hostname", "github.com", "--method", method, path, "--input", "-"]).env("GH_PROMPT_DISABLED", "1").env("GH_PAGER", "cat");
        let (status, stdout, stderr) = crate::platform::run_in_process_group_with_input(command, "GitHub", Duration::from_secs(30), Some(body.to_string()))?;
        if !status.success() {
            return Err(crate::checks::short(stderr.trim(), 300));
        }
        if stdout.trim().is_empty() { Ok(Value::Null) } else { serde_json::from_str(&stdout).map_err(|e| format!("GitHub returned invalid JSON: {e}")) }
    }
}

pub(crate) fn graphql(api: &Api, query: &str, variables: Value) -> Result<Value, String> {
    let mut v = api("POST", "graphql", &json!({"query": query, "variables": variables}))?;
    match v["errors"][0]["message"].as_str() {
        Some(e) => Err(crate::checks::short(e, 300)),
        None => Ok(v["data"].take()),
    }
}

// ---- what is kept -----------------------------------------------------------------------

/// The GitHub Project's ids.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectIds {
    pub id: String,
    pub number: u32,
    pub field: String,
    /// The column of each lane.
    pub options: BTreeMap<String, String>,
}

/// Where a board's rounds are.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// The newest change of an issue that was read, as GitHub writes it.
    pub since: Option<String>,
    /// Pull requests merged after this were not looked at.
    pub pulls: i64,
    pub project: Option<ProjectIds>,
    pub synced_at: Option<i64>,
    pub problem: Option<String>,
    pub fails: u32,
    pub retry_at: i64,
}

/// What a listed person asked for on GitHub while the card could not change: it is looked at again until it can.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Asked {
    pub who: String,
    pub at: i64,
    /// The text, or the number of the pull request that landed.
    pub what: String,
}

impl Asked {
    fn by(&self) -> Change {
        Change { who: self.who.clone(), at: self.at }
    }
}

/// What a card and its issue last agreed on, and what was said about them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
    pub node: String,
    pub item: Option<String>,
    pub title: String,
    /// Moe's block of the body, and the text under it.
    pub head: String,
    pub text: String,
    /// The spec when it and the text there were last the same. While the card's spec is still this one, the text is of both sides, also when
    /// `text` is a change that was not taken.
    pub agreed: Option<String>,
    /// A text that waits for the card to be free. Moe leaves it there meanwhile.
    pub asked: Option<Asked>,
    /// A pull request that landed and waits the same way.
    pub pull: Option<Asked>,
    /// The text there is the card's spec, put there by Moe.
    pub published: bool,
    pub urgent: bool,
    pub lane: String,
    /// The same lane, as GitHub shows it: by labels, by the Project's column, by open and closed.
    pub labels: Vec<String>,
    pub column: Option<String>,
    pub closed: bool,
    pub not_planned: bool,
    /// The listed person the issue is assigned to.
    pub assignee: Option<String>,
    /// Who else it is assigned to: said once.
    pub others: Vec<String>,
    /// The last comment that was brought.
    pub comment: i64,
    /// The last refusal to publish that was said.
    pub refused: String,
    pub error: String,
    pub fails: u32,
    pub retry_at: i64,
}

/// How long to wait after `fails` failures in a row: 30 s, 1 min, ... 1 h.
pub fn backoff(fails: u32) -> i64 {
    (30_i64 << fails.saturating_sub(1).min(7)).min(3600)
}

// ---- what GitHub says ---------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct Change {
    /// Empty when GitHub does not say: nobody is trusted then.
    pub who: String,
    pub at: i64,
}

#[derive(Clone, Debug, Default)]
struct TimelineEvent {
    kind: String,
    by: Change,
    /// The label, or who was assigned.
    value: String,
}

#[derive(Clone, Debug, Default)]
pub struct Issue {
    pub number: i64,
    pub node: String,
    pub title: String,
    body: String,
    author: String,
    closed: bool,
    not_planned: bool,
    lanes: Vec<String>,
    urgent: bool,
    assignees: Vec<String>,
    edited: Change,
    events: Vec<TimelineEvent>,
    comments: Vec<(i64, String, String)>,
}

#[derive(Clone, Debug, Default)]
struct Item {
    id: String,
    column: Option<String>,
    by: Change,
}

#[derive(Clone, Debug, Default)]
struct Pull {
    number: i64,
    text: String,
    by: Change,
}

#[derive(Debug, Default)]
pub struct Remote {
    pub viewer: String,
    pub issues: Vec<Issue>,
    /// By issue; `None` when there is no Project yet.
    items: Option<HashMap<i64, Item>>,
    pulls: Vec<Pull>,
    pub since: Option<String>,
    pub pulls_until: i64,
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn time(v: &Value) -> i64 {
    v.as_str().and_then(|s| s.parse::<jiff::Timestamp>().ok()).map_or(0, jiff::Timestamp::as_second)
}

fn change(v: &Value) -> Change {
    Change { who: text(&v["actor"]["login"]), at: time(&v["createdAt"]) }
}

fn nodes(v: &Value) -> impl Iterator<Item = &Value> {
    v["nodes"].as_array().into_iter().flatten()
}

/// Pages a round reads at most; what is left comes in the next one, from where this stopped.
const PAGES: usize = 20;

const ISSUES: &str = "query($owner:String!,$name:String!,$filter:IssueFilters,$states:[IssueState!],$after:String,$base:String){viewer{login} repository(owner:$owner,name:$name){isPrivate
issues(first:50,after:$after,states:$states,filterBy:$filter,orderBy:{field:UPDATED_AT,direction:ASC}){pageInfo{hasNextPage endCursor} nodes{number id title body state stateReason updatedAt author{login} editor{login} lastEditedAt
labels(first:50){nodes{name}} assignees(first:10){nodes{login}} comments(last:50){nodes{fullDatabaseId author{login} body}}
timelineItems(last:50,itemTypes:[RENAMED_TITLE_EVENT,LABELED_EVENT,UNLABELED_EVENT,CLOSED_EVENT,REOPENED_EVENT,ASSIGNED_EVENT]){nodes{__typename
... on RenamedTitleEvent{actor{login} createdAt} ... on LabeledEvent{actor{login} createdAt label{name}} ... on UnlabeledEvent{actor{login} createdAt label{name}}
... on ClosedEvent{actor{login} createdAt} ... on ReopenedEvent{actor{login} createdAt} ... on AssignedEvent{actor{login} createdAt assignee{... on User{login}}}}}}}
pullRequests(states:MERGED,baseRefName:$base,first:30,orderBy:{field:UPDATED_AT,direction:DESC}){nodes{number title body headRefName mergedAt mergedBy{login}}}}}";

const ITEMS: &str = "query($id:ID!,$after:String){node(id:$id){... on ProjectV2{items(first:100,after:$after){pageInfo{hasNextPage endCursor} nodes{id
fieldValueByName(name:\"Status\"){... on ProjectV2ItemFieldSingleSelectValue{name}}
content{... on Issue{number repository{nameWithOwner} timelineItems(last:1,itemTypes:[PROJECT_V2_ITEM_STATUS_CHANGED_EVENT]){nodes{... on ProjectV2ItemStatusChangedEvent{actor{login} createdAt status}}}}}}}}}}";

/// Stops at a repository everybody reads when `elsewhere` has something to say of it: it is not the one of the project's own folder.
pub(crate) fn closed_to_others(repository: &Value, elsewhere: Option<&str>) -> Result<(), String> {
    elsewhere.filter(|_| repository["isPrivate"] != true).map_or(Ok(()), |no| Err(no.into()))
}

/// Reads what changed on GitHub since the last round. Only reads.
pub fn read(api: &Api, repo: &str, base: Option<&str>, state: &State, elsewhere: Option<&str>) -> Result<Remote, String> {
    let (owner, name) = repo.split_once('/').ok_or("the repository is not owner/repo")?;
    let mut out = Remote { since: state.since.clone(), pulls_until: state.pulls, ..Default::default() };
    let filter = state.since.as_ref().map_or_else(|| json!({}), |s| json!({"since": s}));
    // The first time only what is open counts: old, closed issues are not work.
    let states = if state.since.is_some() { json!(["OPEN", "CLOSED"]) } else { json!(["OPEN"]) };
    let mut after = Value::Null;
    for page in 0..PAGES {
        let data = graphql(api, ISSUES, json!({"owner": owner, "name": name, "filter": filter, "states": states, "after": after, "base": base}))?;
        let r = &data["repository"];
        if page == 0 {
            out.viewer = text(&data["viewer"]["login"]);
            if r.is_null() {
                return Err(format!("GitHub shows no repository {repo} to this account"));
            }
            closed_to_others(r, elsewhere)?;
            for p in nodes(&r["pullRequests"]).filter(|_| base.is_some()) {
                let by = Change { who: text(&p["mergedBy"]["login"]), at: time(&p["mergedAt"]) };
                if by.at > state.pulls {
                    out.pulls_until = out.pulls_until.max(by.at);
                    let branch = text(&p["headRefName"]).replace('/', " ");
                    out.pulls.push(Pull { number: p["number"].as_i64().unwrap_or_default(), text: format!("{}\n{}\n{branch}", text(&p["title"]), text(&p["body"])), by });
                }
            }
        }
        for n in nodes(&r["issues"]) {
            out.since = n["updatedAt"].as_str().map(str::to_string).or(out.since);
            out.issues.push(issue(n));
        }
        let info = &r["issues"]["pageInfo"];
        if info["hasNextPage"] != true {
            break;
        }
        after = info["endCursor"].clone();
    }
    if let Some(p) = &state.project {
        out.items = Some(read_items(api, repo, &p.id)?);
    }
    Ok(out)
}

fn read_items(api: &Api, repo: &str, project: &str) -> Result<HashMap<i64, Item>, String> {
    let (mut items, mut after) = (HashMap::new(), Value::Null);
    loop {
        let data = graphql(api, ITEMS, json!({"id": project, "after": after}))?;
        let page = &data["node"]["items"];
        if !page["nodes"].is_array() {
            return Err("GitHub does not show the Project to this account".into());
        }
        for n in nodes(page) {
            let (content, column) = (&n["content"], n["fieldValueByName"]["name"].as_str().map(str::to_string));
            if let Some(number) = content["number"].as_i64().filter(|_| text(&content["repository"]["nameWithOwner"]).eq_ignore_ascii_case(repo)) {
                // An event that does not say this column is not the one that chose it.
                let by = nodes(&content["timelineItems"]).find(|e| e["status"].as_str() == column.as_deref()).map(change).unwrap_or_default();
                items.insert(number, Item { id: text(&n["id"]), column: column.map(|c| lane_named(&c).map_or(c, str::to_string)), by });
            }
        }
        if page["pageInfo"]["hasNextPage"] != true {
            return Ok(items);
        }
        after = page["pageInfo"]["endCursor"].clone();
    }
}

fn issue(n: &Value) -> Issue {
    let labels: Vec<String> = nodes(&n["labels"]).map(|l| text(&l["name"])).collect();
    let events = nodes(&n["timelineItems"]).map(|e| {
        let value = e["label"]["name"].as_str().or(e["assignee"]["login"].as_str()).unwrap_or_default().to_string();
        TimelineEvent { kind: text(&e["__typename"]), by: change(e), value }
    });
    let id = |c: &Value| c["fullDatabaseId"].as_i64().or_else(|| c["fullDatabaseId"].as_str()?.parse().ok()).unwrap_or_default();
    let mut lanes: Vec<String> = labels.iter().filter_map(|l| lane_named(l.strip_prefix("moe:")?)).map(str::to_string).collect();
    lanes.sort();
    Issue {
        number: n["number"].as_i64().unwrap_or_default(),
        node: text(&n["id"]),
        title: text(&n["title"]),
        body: text(&n["body"]),
        author: text(&n["author"]["login"]),
        closed: n["state"] == "CLOSED",
        not_planned: n["state"] == "CLOSED" && matches!(n["stateReason"].as_str(), Some("NOT_PLANNED" | "DUPLICATE")),
        lanes,
        urgent: labels.iter().any(|l| l == URGENT),
        assignees: nodes(&n["assignees"]).map(|a| text(&a["login"])).collect(),
        edited: Change { who: text(&n["editor"]["login"]), at: time(&n["lastEditedAt"]) },
        events: events.collect(),
        comments: nodes(&n["comments"]).map(|c| (id(c), text(&c["author"]["login"]), text(&c["body"]))).collect(),
    }
}

impl Issue {
    /// Who last did one of `kinds` to `value` (any, when `None`).
    fn last(&self, kinds: &[&str], value: Option<&str>) -> Change {
        self.events.iter().rfind(|e| kinds.contains(&e.kind.as_str()) && value.is_none_or(|v| e.value.eq_ignore_ascii_case(v))).map(|e| e.by.clone()).unwrap_or_default()
    }
}

// ---- how a card is written there ---------------------------------------------------------------

pub const URGENT: &str = "moe:urgent";

/// A lane as GitHub shows it, in a label (`moe:needs-you`) and in the Project's column.
pub fn shown(lane: &str) -> String {
    lane.replace('_', "-")
}

pub fn label(lane: &str) -> String {
    format!("moe:{}", shown(lane))
}

pub fn lane_named(name: &str) -> Option<&'static str> {
    let name = name.trim().to_lowercase().replace([' ', '-'], "_");
    LANES.into_iter().find(|l| *l == name)
}

/// Line ends as Moe writes them, with nothing around: GitHub's editor changes both.
fn plain(text: &str) -> String {
    text.replace("\r\n", "\n").trim().to_string()
}

fn title_of(code: &str, title: &str) -> String {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{code} {title}").chars().take(256).collect()
}

const HEAD_END: &str = "<!-- /moe -->";

/// The code comes first so that an issue whose number was lost can be found again.
fn head_of(card: &Card, lane: &str, deps: &[String], repo: &str) -> String {
    let code = card.code();
    let waits = if deps.is_empty() { String::new() } else { format!(" · depends on {}", deps.join(", ")) };
    format!("<!-- moe:{code} -->\n**{code}** · {}{waits}\nhttps://github.com/{repo}\n{HEAD_END}", shown(lane))
}

/// Moe's block and the rest of a body.
fn split_body(body: &str) -> (String, String) {
    let body = plain(body);
    let Some((start, end)) = body.find("<!-- moe:").and_then(|s| Some((s, s + body[s..].find(HEAD_END)? + HEAD_END.len()))) else { return (String::new(), body) };
    (body[start..end].to_string(), plain(&format!("{}{}", &body[..start], &body[end..])))
}

pub(crate) fn body_of(head: &str, text: &str) -> String {
    if text.is_empty() { head.to_string() } else { format!("{head}\n\n{text}") }
}

// ---- the plan -------------------------------------------------------------------------------------

/// What a round goes by, besides the two sides.
pub struct Rules<'a> {
    pub board: &'a GithubBoard,
    /// The user's private words.
    pub words: &'a [String],
    /// The keys of the sessions that are working now.
    pub working: &'a HashSet<String>,
    pub i: &'a I18n,
    pub now: i64,
}

impl Rules<'_> {
    /// Whether what `who` does on GitHub counts: the repository's owner, and who the user listed.
    fn listed(&self, who: &str) -> bool {
        let owner = self.board.repo.split('/').next().unwrap_or_default();
        !who.is_empty() && (who.eq_ignore_ascii_case(owner) || self.board.people.iter().any(|p| p.eq_ignore_ascii_case(who)))
    }

    fn say(&self, key: &str, who: &str, what: &str) -> String {
        let who = if who.is_empty() { "?" } else { who };
        self.i.ta(key, &[("who", who.to_string().into()), ("what", what.to_string().into())])
    }
}

/// What goes to GitHub for one card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Push {
    pub create: bool,
    pub title: Option<String>,
    /// Moe's block and the text under it.
    pub body: Option<(String, String)>,
    pub closed: Option<bool>,
    pub urgent: Option<bool>,
    /// The lane the labels show, and the labels that leave.
    pub label: Option<String>,
    pub unlabel: Vec<String>,
    pub column: Option<String>,
}

pub struct CardPlan {
    /// The card as the plan saw it.
    pub card: Card,
    pub edit: CardEdit,
    /// The lane it goes to and the note it goes with.
    pub lane: Option<(String, String)>,
    pub person: Option<Option<String>>,
    /// What was taken from GitHub, and what was not: all of it goes to the card's log.
    pub took: Vec<String>,
    pub held: Vec<String>,
    /// What both sides agree on once the card changed; `before` is what is saved now.
    pub seen: Seen,
    pub before: Seen,
    pub push: Push,
    pub publishes: bool,
}

#[derive(Default)]
pub struct Plan {
    /// Issues that become cards.
    pub new: Vec<Issue>,
    pub strangers: Vec<String>,
    pub cards: Vec<CardPlan>,
}

/// Decides a round. It reads the cards here, after GitHub answered, so what it decides on is as fresh as it can be.
pub fn plan(db: &Db, project: &str, rules: &Rules, remote: &Remote) -> moe_db::Result<Plan> {
    let mut seen: HashMap<i64, Seen> = db.github_seen(project)?.into_iter().map(|(id, s)| (id, serde_json::from_str(&s).unwrap_or_default())).collect();
    let mut cards = db.cards(Some(project))?;
    cards.sort_by_key(|c| c.id);
    let mut left: HashMap<i64, &Issue> = remote.issues.iter().map(|i| (i.number, i)).collect();
    let taken: HashSet<i64> = cards.iter().filter_map(|c| c.issue).collect();
    let mut out = Plan::default();
    for mut card in cards {
        // An issue Moe made and lost the number of (the answer never came): it is this card's.
        if card.issue.is_none() {
            let mark = format!("<!-- moe:{} -->", card.code());
            let lost = remote.issues.iter().find(|i| !taken.contains(&i.number) && i.author.eq_ignore_ascii_case(&remote.viewer) && i.body.trim_start().starts_with(&mark));
            card.issue = lost.map(|i| i.number);
        }
        let issue = card.issue.and_then(|n| left.remove(&n));
        let s = seen.remove(&card.id);
        if card.issue.is_none() && card.lane == "done" {
            continue;
        }
        let deps = db.card_deps(card.id)?.into_iter().map(|d| db.card_code(d)).collect::<Vec<_>>();
        let at = |field: &str| db.field_changed_at(card.id, field).unwrap_or_default();
        out.cards.push(plan_card(rules, remote, card.clone(), s, issue, &deps, &at));
    }
    let mut new: Vec<&Issue> = left.into_values().filter(|i| !i.closed).collect();
    new.sort_by_key(|i| i.number);
    for i in new {
        if rules.listed(&i.author) {
            out.new.push(i.clone());
        } else {
            out.strangers.push(rules.say("gh-stranger-issue", &i.author, &format!("#{}", i.number)));
        }
    }
    Ok(out)
}

/// The card a new issue becomes, and what both sides agree on from the start. Its code and lane go to GitHub in the next round.
pub fn card_of(project: &str, i: &Issue) -> (moe_db::NewCard, Seen) {
    let (head, text) = split_body(&i.body);
    let title = Some(i.title.trim()).filter(|t| !t.is_empty()).map_or_else(|| format!("#{}", i.number), str::to_string);
    let new = moe_db::NewCard { project: project.into(), title, spec: text.clone(), urgent: i.urgent, ..Default::default() };
    (new, Seen { node: i.node.clone(), title: i.title.clone(), head, text, urgent: i.urgent, lane: "inbox".into(), ..Default::default() })
}

/// Whether a session has the card, idle or not. What a worker was asked for does not change under it, as with an edit on the board.
fn has_session(card: &Card) -> bool {
    card.lane != "done" && card.session_key.is_some()
}

/// Whether a worker or the orchestrator is at the card, so it does not move: it is in progress, or its session is working now. A card keeps
/// its session in `ready` and `needs_you`, where nobody may be at it any more.
pub(crate) fn in_hand(card: &Card, working: &HashSet<String>) -> bool {
    let at_it = |key: &String| matches!(card.lane.as_str(), "building" | "validating") || working.contains(key);
    has_session(card) && card.session_key.as_ref().is_some_and(at_it)
}

/// One card's plan while it is made.
struct Draft<'a> {
    rules: &'a Rules<'a>,
    held: bool,
    took: Vec<String>,
    not: Vec<String>,
}

impl Draft<'_> {
    /// Whether what GitHub asks for replaces the card's. `mine` is the card's own change since both agreed, with its time. What is not taken, and
    /// what is replaced, is written down.
    fn takes(&mut self, by: &Change, what: &str, mine: Option<(i64, String)>) -> bool {
        let r = self.rules;
        if !r.listed(&by.who) {
            self.not.push(r.say("gh-not-listed", &by.who, what));
        } else if self.held {
            self.not.push(r.say("gh-held", &by.who, what));
        } else if mine.as_ref().is_some_and(|(at, _)| *at > by.at) {
            self.not.push(r.say("gh-both-moe", &by.who, what));
        } else {
            self.took.push(r.say("gh-changed", &by.who, what));
            if let Some((_, mine)) = mine {
                self.took.push(r.say("gh-both-github", &by.who, &mine));
            }
            return true;
        }
        false
    }
}

fn plan_card(rules: &Rules, remote: &Remote, card: Card, before: Option<Seen>, issue: Option<&Issue>, deps: &[String], at: &dyn Fn(&str) -> i64) -> CardPlan {
    let i = rules.i;
    let code = card.code();
    // Nothing is agreed on yet: whatever the issue says is where it starts.
    let before = before.unwrap_or_default();
    let first = before.node.is_empty();
    let mut seen = before.clone();
    let mut d = Draft { rules, held: has_session(&card), took: vec![], not: vec![] };
    let mut edit = CardEdit::default();
    let (mut title, mut spec, mut urgent, mut lane) = (card.title.clone(), card.spec.clone(), card.urgent, card.lane.clone());
    let what = |key: &str, x: &str| i.ta(key, &[("x", crate::checks::short(x, 300).into())]);
    let lane_name = |l: &str| what("gh-lane", &i.t(&format!("lane-{l}")));

    if let Some(x) = issue.filter(|_| first) {
        let (head, text) = split_body(&x.body);
        let published = card.public_spec && text == plain(&spec);
        seen = Seen { published, node: x.node.clone(), title: x.title.clone(), head, text, urgent: x.urgent, lane: card.lane.clone(), labels: x.lanes.clone(), closed: x.closed, ..seen };
    }
    if plain(&spec) == seen.text {
        seen.agreed = Some(seen.text.clone());
    }
    // Not public any more: what Moe put there leaves, and what is there is not the card's.
    let revoked = !card.public_spec && seen.published;
    if revoked {
        (seen.agreed, seen.asked) = (None, None);
    }
    // The spec there and here are the same text: published by a person's choice, or come from GitHub in the first place and not changed here since.
    let shared = card.public_spec || seen.agreed.as_ref() == Some(&plain(&spec));
    let mut news = false;
    if let Some(x) = issue {
        if x.title != seen.title {
            let new = x.title.trim().strip_prefix(&code).unwrap_or(&x.title).trim().to_string();
            // Only the code or the spaces changed: the push below puts them back.
            if title_of(&code, &new) != title_of(&code, &title) && !new.is_empty() {
                let mine = (title_of(&code, &title) != seen.title).then(|| (at("title"), what("gh-title", &title)));
                if d.takes(&x.last(&["RenamedTitleEvent"], None), &what("gh-title", &new), mine) {
                    (title, edit.title) = (new.clone(), Some(new));
                }
            }
            seen.title.clone_from(&x.title);
        }
        if x.urgent != seen.urgent {
            let word = |on: bool| i.t(if on { "gh-urgent" } else { "gh-not-urgent" });
            if x.urgent != urgent && d.takes(&x.last(&["LabeledEvent", "UnlabeledEvent"], Some(URGENT)), &word(x.urgent), None) {
                (urgent, edit.urgent) = (x.urgent, Some(x.urgent));
            }
            seen.urgent = x.urgent;
        }
        let (head, body) = split_body(&x.body);
        if body != seen.text {
            let (who, same) = (&x.edited.who, body == plain(&spec));
            if !same && !shared {
                d.not.push(rules.say("gh-private-text", who, &crate::checks::short(&body, 300)));
            } else if rules.listed(who) {
                news = !same;
                seen.asked = news.then(|| Asked { who: who.clone(), at: x.edited.at, what: body.clone() });
            } else if !same {
                d.takes(&x.edited, &what("gh-text", &body), None);
            }
            seen.text = body;
        }
        seen.head = head;
        let last = seen.comment;
        for (id, who, words) in x.comments.iter().filter(|(id, ..)| *id > last) {
            // Agents read the log: a stranger's words do not get there.
            if rules.listed(who) { d.took.push(rules.say("gh-comment", who, words)) } else { d.not.push(rules.say("gh-comment-ignored", who, "")) }
            seen.comment = (*id).max(seen.comment);
        }
    }

    if let Some(a) = seen.asked.clone() {
        if !shared {
            // It changed here while the text waited, and that is private.
            d.not.push(rules.say("gh-private-text", &a.who, &crate::checks::short(&a.what, 300)));
            seen.asked = None;
        } else if d.held && rules.listed(&a.who) {
            if news {
                d.not.push(rules.say("gh-waits", &a.who, &what("gh-text", &a.what)));
            }
        } else {
            seen.asked = None;
            let mine = (seen.agreed.as_ref() != Some(&plain(&spec))).then(|| (at("spec"), what("gh-text", &spec)));
            if a.what != plain(&spec) && d.takes(&a.by(), &what("gh-text", &a.what), mine) {
                (spec, edit.spec) = (a.what.clone(), Some(a.what.clone()));
                seen.agreed = Some(a.what);
            }
        }
    }

    let item = remote.items.as_ref().and_then(|items| items.get(&card.issue?));
    d.held = in_hand(&card, rules.working);
    let mut lane_after = plan_lane(&mut d, remote, &card, issue, item, &mut seen, first, at, &lane_name);
    if let Some((to, _)) = &lane_after {
        lane.clone_from(to);
    }
    seen.not_planned &= lane == "done";

    let person = plan_person(&mut d, &card, issue, &mut seen);
    if person == Some(None) && lane_after.is_none() && matches!(card.lane.as_str(), "building" | "validating") {
        lane = "inbox".into();
        lane_after = Some((lane.clone(), d.took.last().cloned().unwrap_or_default()));
    }
    seen.lane.clone_from(&lane);

    // What is still different goes to GitHub.
    let head = head_of(&card, &lane, deps, &rules.board.repo);
    let new_title = title_of(&code, &title);
    // A draft is between the person and who wrote it: nobody else reads it before the yes.
    let mut push = Push { create: card.issue.is_none() && !card.draft, ..Default::default() };
    let mut refused = None;
    let mut publish = seen.text.clone();
    let mut publishes = seen.published;
    // What the text there should be. For a card that shares none, what is there stays.
    let target = match &seen.asked {
        _ if revoked => Some(String::new()),
        Some(a) => Some(a.what.clone()),
        None => shared.then(|| plain(&spec)),
    };
    if let Some(t) = target.filter(|t| *t != seen.text) {
        match private::find(&t, rules.words) {
            Some(p) => refused = Some(("gh-private-spec", p)),
            None => (publish, publishes) = (t, !revoked && (seen.published || (card.public_spec && seen.asked.is_none()))),
        }
    }
    let stop = private::find(&new_title, rules.words).or_else(|| private::find(&head, rules.words));
    if let Some(p) = stop {
        refused = Some(("gh-private-title", p));
    }
    let said = refused.map_or_default(|(key, p): (&str, Private)| what(key, &i.t(&format!("private-{}", p.code()))));
    if !said.is_empty() && said != seen.refused {
        tracing::warn!(card = card.id, "not published: {}", refused.map_or_default(|(_, p)| p.to_string()));
        d.not.push(said.clone());
    }
    seen.refused = said;
    if stop.is_none() && seen.retry_at <= rules.now {
        push.title = (new_title != seen.title).then_some(new_title);
        push.body = (head != seen.head || publish != seen.text).then_some((head, publish));
        push.urgent = (urgent != seen.urgent).then_some(urgent);
        push.closed = ((lane == "done") != seen.closed).then_some(lane == "done");
        push.label = (!seen.labels.contains(&lane)).then(|| lane.clone());
        push.unlabel = seen.labels.iter().filter(|l| **l != lane).cloned().collect();
        push.column = (seen.column.as_ref() != Some(&lane)).then_some(lane);
    } else {
        push = Push::default();
    }
    CardPlan { card, edit, lane: lane_after, person, took: d.took, held: d.not, seen, before, push, publishes }
}

/// The lane GitHub asks for, by a label, by a column, by closing, or by a pull request that landed: the newest one that counts. The lane and the note
/// it goes with.
#[allow(clippy::too_many_arguments)]
fn plan_lane(d: &mut Draft, remote: &Remote, card: &Card, issue: Option<&Issue>, item: Option<&Item>, seen: &mut Seen, first: bool, at: &dyn Fn(&str) -> i64, name: &dyn Fn(&str) -> String) -> Option<(String, String)> {
    let mut asked: Vec<(String, Change, String)> = vec![];
    let mut not_planned = false;
    if let Some(x) = issue {
        for l in x.lanes.iter().filter(|l| !seen.labels.contains(l)) {
            asked.push((l.clone(), x.last(&["LabeledEvent"], Some(&label(l))), name(l)));
        }
        seen.labels.clone_from(&x.lanes);
        if x.closed != seen.closed {
            let to = if x.closed { "done" } else { "inbox" };
            asked.push((to.into(), x.last(&["ClosedEvent", "ReopenedEvent"], None), name(to)));
            not_planned = x.not_planned;
            seen.closed = x.closed;
        }
    }
    if let Some(x) = item {
        if seen.column.is_some() && x.column != seen.column && let Some(l) = x.column.as_deref().and_then(lane_named) {
            asked.push((l.into(), x.by.clone(), name(l)));
        }
        (seen.item, seen.column) = (Some(x.id.clone()), x.column.clone());
    } else if remote.items.is_some() && card.lane != "done" {
        // Taken out of the Project: it goes back in.
        (seen.item, seen.column) = (None, None);
    }
    let i = d.rules.i;
    let landed = |n: &str| i.ta("gh-pull", &[("n", n.to_string().into())]);
    let mut news = false;
    for p in &remote.pulls {
        // Only by the project's letters: `#12` is GitHub's own number.
        if moe_core::code::refs(&p.text).iter().any(|(_, r)| r.id == card.id && r.code.is_some() && r.code == card.project_code) {
            let pull = Asked { who: p.by.who.clone(), at: p.by.at, what: p.number.to_string() };
            if !d.rules.listed(&pull.who) {
                asked.push(("done".into(), pull.by(), landed(&pull.what)));
            } else if seen.pull.as_ref() != Some(&pull) {
                (seen.pull, news) = (Some(pull), true);
            }
        }
    }
    // The merge happened, whatever the card did since: it waits for whoever is on the card, and no later move of theirs undoes it.
    let mut merged = None;
    if card.lane == "done" {
        seen.pull = None;
    } else if !d.held {
        merged = seen.pull.take().map(|p| (p.by(), landed(&p.what)));
        asked.extend(merged.iter().map(|(by, what)| ("done".into(), by.clone(), what.clone())));
    } else if let Some(p) = seen.pull.as_ref().filter(|_| news) {
        let said = d.rules.say("gh-waits", &p.who, &landed(&p.what));
        d.not.push(said);
    }
    asked.retain(|(l, ..)| *l != card.lane);
    // The newest last: it is the one that stays. One that does not count never hides one that does.
    asked.sort_by_key(|(_, by, _)| (d.rules.listed(&by.who), by.at));
    let last = asked.pop();
    for (_, by, what) in asked.iter().filter(|(_, by, _)| !d.rules.listed(&by.who)) {
        d.takes(by, what, None);
    }
    let (to, by, what) = last?;
    let by_merge = merged.is_some_and(|(_, m)| m == what);
    let mine = (!first && !by_merge && card.issue.is_some() && card.lane != seen.lane).then(|| (at("lane"), name(&card.lane)));
    if !d.takes(&by, &what, mine) {
        return None;
    }
    seen.not_planned = not_planned && to == "done";
    let note = if seen.not_planned { d.rules.i.t("gh-not-planned") } else { d.rules.say("gh-changed", &by.who, &what) };
    Some((to, note))
}

/// Who has the card, by the issue's assignment. It is asked for again until the card is free to be given.
fn plan_person(d: &mut Draft, card: &Card, issue: Option<&Issue>, seen: &mut Seen) -> Option<Option<String>> {
    let r = d.rules;
    let mut news = false;
    if let Some(x) = issue {
        let by_listed = |who: &&String| r.listed(who) && r.listed(&x.last(&["AssignedEvent"], Some(who.as_str())).who);
        let who = x.assignees.iter().find(by_listed).cloned();
        let others: Vec<String> = x.assignees.iter().filter(|a| !by_listed(a)).cloned().collect();
        for o in others.iter().filter(|o| !seen.others.contains(o)) {
            d.not.push(r.say("gh-assign-ignored", o, ""));
        }
        news = who != seen.assignee;
        (seen.assignee, seen.others) = (who, others);
    }
    if seen.assignee == card.person {
        return None;
    }
    match &seen.assignee {
        // Its session may come back to it, so an idle one counts here.
        Some(who) if has_session(card) => {
            if news {
                d.not.push(r.say("gh-person-waits", who, ""));
            }
            return None;
        }
        Some(who) => d.took.push(r.say("gh-person", who, "")),
        None => d.took.push(r.say("gh-person-gone", card.person.as_deref().unwrap_or_default(), "")),
    }
    Some(seen.assignee.clone())
}

impl CardPlan {
    /// Whether the card itself changes.
    pub fn changes_card(&self) -> bool {
        self.edit != CardEdit::default() || self.lane.is_some() || self.person.is_some()
    }
}

/// The plan in lines, for the dry run.
pub fn preview(plan: &Plan, i: &I18n, no_project: bool) -> GithubPreview {
    let mut p = GithubPreview::default();
    let created = plan.cards.iter().filter(|c| c.push.create).count();
    if created > 0 {
        p.out.push(i.ta("gh-out-count", &[("n", created.into())]));
    }
    if no_project {
        p.out.push(i.t("gh-out-project"));
    }
    for c in &plan.cards {
        let (code, push) = (c.card.code(), &c.push);
        let spec = push.body.as_ref().is_some_and(|(_, text)| *text != c.seen.text);
        let mut parts = vec![];
        if let Some(t) = push.title.as_ref().filter(|_| !push.create) {
            parts.push(i.ta("gh-title", &[("x", t.clone().into())]));
        }
        if push.create || push.label.is_some() || push.column.is_some() || push.closed.is_some() {
            parts.push(i.ta("gh-lane", &[("x", i.t(&format!("lane-{}", c.seen.lane)).into())]));
        }
        if let Some(u) = push.urgent {
            parts.push(i.t(if u { "gh-urgent" } else { "gh-not-urgent" }));
        }
        if spec {
            parts.push(i.t(if c.publishes { "gh-out-spec" } else { "gh-out-text" }));
        } else if push.body.is_some() && parts.is_empty() {
            parts.push(i.t("gh-out-block"));
        }
        if !parts.is_empty() {
            let parts = parts.join(", ");
            let key = if push.create { "gh-out-create" } else { "gh-out-change" };
            p.out.push(i.ta(key, &[("title", push.title.clone().unwrap_or_else(|| code.clone()).into()), ("what", parts.into())]));
        }
        p.back.extend(c.took.iter().map(|t| format!("{code}: {t}")));
        p.held.extend(c.held.iter().map(|t| format!("{code}: {t}")));
    }
    p.back.extend(plan.new.iter().map(|n| i.ta("gh-back-new", &[("n", n.number.into()), ("title", n.title.clone().into())])));
    p.held.extend(plan.strangers.iter().cloned());
    p
}

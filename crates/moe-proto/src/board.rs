//! What the board commands of stage 5 of the Rune app carry (card #1125).

use std::collections::BTreeMap;

use moe_core::machines::{Machine, ProjectLoad, Usage};
use serde::{Deserialize, Serialize};

/// A frame of a design document, as MCP `board_link_design` names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignRef {
    pub doc: String,
    pub frame: i64,
}

/// One line of a card's log.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardLogEntry {
    /// Unix seconds.
    pub at: i64,
    /// `move`, `note`, `decision`, `gate`, `brief`, ...
    pub kind: String,
    pub text: String,
    /// Who said it, as in [`CardComment::who`]. Additive in v1: none for what Moe wrote itself, and for a line from before it was kept.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub who: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
}

/// `GetCardLog`, oldest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardLog {
    pub card: i64,
    pub entries: Vec<CardLogEntry>,
}

/// Something said on an issue (card MOE-1590), apart from its log. This and what follows it are additive in v1.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardComment {
    pub id: i64,
    /// Unix seconds.
    pub at: i64,
    /// `person`, `orchestrator`, `agent`, `member` (of the council) or `impact`.
    pub who: String,
    /// The name of the agent, or the code of the member (`ux`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The comment this one answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<i64>,
    /// `said`, `thinking` or `failed`.
    pub state: String,
    /// The skill a member should have had and was not found.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lacks: String,
    /// The round of the review it is of (card MOE-1591). This and what follows it come only on a comment of a review, whose `who` may also be
    /// `reviewer` or `adversary`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round: Option<i64>,
    /// Where in the change: the file from the project's folder, its line, and what that line said.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<i64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote: String,
    /// `open`, `fixed`, `disagreed` or `closed`; empty when nobody waits for what becomes of it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mark: String,
    /// The commit that fixed it, or why not.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub answer: String,
    /// It asks the person for a member of the council in the review: the code of the member, until they answer by marking it or not.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub asks: String,
}

/// `GetCardTalk`: the comments oldest first, who of the council the issue is marked with, and the impact while there is no report.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardTalk {
    pub card: i64,
    pub comments: Vec<CardComment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
    /// `thinking` or `failed`; absent when there is a report, or nothing to say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impact: Option<String>,
}

/// `GetCardReviews`: the rounds of the review of an issue, the oldest first, and what it lacks to go in (card MOE-1591).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardReviews {
    pub card: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rounds: Vec<ReviewRound>,
    /// Everything that keeps it from being integrated now, in the order the integration refuses by it. Empty: it can go in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<CardMissing>,
    /// The project lets the council and the adversary review.
    #[serde(default)]
    pub council: bool,
    /// The next round has an adversary.
    #[serde(default)]
    pub adversary: bool,
}

/// A round of a review. What was said of the lines is in [`CardTalk`], by `round`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewRound {
    /// 1 is the first.
    pub round: i64,
    pub commit: String,
    /// What who made it said when it was handed over.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub said: String,
    /// Unix seconds.
    pub started_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    /// `approved`, `changes`, `refused`, `person` (no agreement: the person decides), `failed`, `tests`, `moved`, `skipped` or `stopped`; empty while
    /// it is open.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub outcome: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reviews: Vec<ReviewVerdict>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<ReviewTest>,
}

/// Who reviews in a round and what they said.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewVerdict {
    /// `reviewer`, `adversary`, `member` or `orchestrator`.
    pub who: String,
    /// The code of the member (`ux`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// `approved`, `changes`, `refused` or `failed`; empty while it reads.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub verdict: String,
    /// The verdict in a sentence.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
    /// What the adversary made happen.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub proof: String,
    /// Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

/// A test of a round.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewTest {
    pub name: String,
    /// `queued`, `running`, `passed`, `failed` or `cancelled`.
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secs: Option<i64>,
    /// The commit it ran on.
    pub commit: String,
    /// The file with its output, on the computer it ran on.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub log: String,
    /// Of one that failed in the last round: the first lines that say why. `GetTestLog` has the rest (card MOE-1592).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub why: Vec<String>,
}

/// `GetCardChanges`: what the branch of an issue changes, from where it left the base (card MOE-1592).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardChanges {
    pub card: i64,
    /// The branch it goes into.
    pub base: String,
    /// The commit that is read. Empty: there is none yet.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub commit: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<CardFile>,
    /// There are more files than these.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
    /// It is in the base already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landed: Option<CardLanded>,
}

/// A file the branch changes. One that was renamed is one that left and one that came.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardFile {
    /// From the top folder of the project.
    pub path: String,
    /// The lines; both 0 for a file that is not text.
    pub added: u64,
    pub removed: u64,
}

/// How an issue came into the base.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardLanded {
    /// The commit that brought it.
    pub commit: String,
    /// Unix seconds.
    pub at: i64,
    /// The first version after it, in a project that keeps one in a file called VERSION.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
}

/// `GetTestLog`: what one test of a round wrote.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestLog {
    pub text: String,
    /// It wrote more: this is the end of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

/// One thing an issue lacks to go in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardMissing {
    /// `bundle`, `lane`, `blocked`, `busy`, `branch`, `impact`, `read`, `tests`, `review`, `comments` or `conflict`.
    pub what: String,
    pub reason: crate::Reason,
    /// In English, for a log.
    pub text: String,
}

/// A frame of an open design document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignFrame {
    pub doc: String,
    pub page: String,
    pub frame: i64,
    pub name: String,
}

/// `ListDesignFrames`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignFrames {
    pub frames: Vec<DesignFrame>,
}

/// `ListDesignFiles`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignFiles {
    pub files: Vec<DesignFile>,
    /// The bytes [`crate::Command::InstallDesignEditor`] would download; 0: nothing is missing that it brings.
    pub download: u64,
    /// There is no FigCraft server for this Moe's system (an Intel Mac): nothing to download.
    #[serde(default)]
    pub unsupported: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignFile {
    /// From the project's folder, with `/`.
    pub path: String,
    pub bytes: u64,
}

/// `OpenDesignFile`: the page, and the address of its socket on the same listener, which works once and for a few seconds. With `view`, only
/// that says something.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignOpened {
    pub page: String,
    pub socket: String,
    /// `host:port` of the listener, for a window on this computer, which has no address of its own to go by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<String>,
    pub edit: bool,
    /// The view it is, when it was asked for as one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<u16>,
}

impl DesignOpened {
    /// The address of the page, as a browser at `origin` opens it: the socket goes in the fragment, which no server sees.
    pub fn address(&self, origin: &str) -> String {
        let socket = format!("{}{}", origin.replacen("http", "ws", 1), self.socket);
        let mut join = String::new();
        for b in socket.bytes() {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                join.push(char::from(b));
            } else {
                join.push_str(&format!("%{b:02X}"));
            }
        }
        format!("{origin}{}#join={join}", self.page)
    }
}

/// A watched pull request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatcherView {
    pub id: String,
    /// `owner/repo#7`.
    pub target: String,
    pub triggers: Vec<String>,
    /// `watching`, `fired`, `paused` or `ended`.
    pub state: String,
    /// Who hears of it: `session` or `board`.
    pub owner: String,
    /// Unix seconds.
    pub last_event: i64,
}

/// `ListWatchers`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Watchers {
    pub watchers: Vec<WatcherView>,
}

/// The engine and model of a role; `None` follows the default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamPick {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// What the next one of a role runs on (MOE-1587), said by the function that starts it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Next {
    pub agent: String,
    /// `None`: the engine's own model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// `lite`, `normal`, `hard` or `extreme`; `None`: a model by its name, or nothing chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<String>,
    /// Who takes over near the end of the plan, while nobody chose the engine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reserve: Option<String>,
    /// The engine whose plan is nearly spent, when this is the spare one, and how much of it is used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spent: Option<String>,
    #[serde(default)]
    pub percent: u8,
    /// The engine is not installed on the computer of the Host.
    #[serde(default)]
    pub missing: bool,
}

/// `GetBoardSettings`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardSettings {
    /// The branch the work starts from and merges into; `None` until someone chooses it.
    pub base: Option<String>,
    /// The start queue is on.
    pub queue: bool,
    pub worker_limit: u32,
    /// The limit of the machine the project runs on (it was one number over every project before MOE-1175); 0 is no limit.
    pub global_worker_limit: u32,
    pub autopilot: bool,
    /// The consequences gate, for every project.
    pub gate: bool,
    pub fsd: bool,
    /// What the project chose, by role: `orchestrator`, `worker`, `reviewer`. A role that follows the default has an empty pick.
    pub team: BTreeMap<String, TeamPick>,
    /// The same, by council role.
    pub council: BTreeMap<String, TeamPick>,
    /// The skill each member of the council has loaded, by member, when it is not the one it starts with (card MOE-1590). This and the next
    /// are additive in v1.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub member_skills: BTreeMap<String, String>,
    /// The agents of the project may not ask its council.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub member_ask_off: bool,
    /// By role, of the team and of the council, what the next one runs on. The executors have none: each issue says its effort.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub next: BTreeMap<String, Next>,
    /// The model an older Moe saved for the executors, not used any more, until the person has read so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dropped_model: Option<String>,
}

/// Where a card is after `StartCard` or `QueueCard`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartState {
    /// It has a worker.
    Started,
    /// It has a place in line.
    Queued,
    /// The consequences gate holds it until someone accepts them.
    Held,
    /// A state from a newer daemon.
    #[serde(other)]
    Unknown,
}

/// `StartCard` and `QueueCard`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardStart {
    pub card: i64,
    pub state: StartState,
    /// The worker's session, when it started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// 1 starts first. A card that waits for another one has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<u32>,
    pub message: String,
}

/// One decision of the council.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CouncilDecisionView {
    /// What `CouncilOverturn` takes.
    pub id: i64,
    /// The card it was about; `None` for a question of the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<i64>,
    /// Unix seconds.
    pub at: i64,
    pub question: String,
    pub choice: String,
    /// What each member said.
    pub record: String,
    pub overturned: bool,
}

/// `ListCouncilDecisions`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CouncilDecisions {
    pub decisions: Vec<CouncilDecisionView>,
}

/// `GetProjectRules`: the file as it is; empty when the project has none and Moe guesses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRules {
    pub text: String,
}

/// One architecture decision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdrInfo {
    pub number: u32,
    pub title: String,
    pub status: String,
}

/// `ListAdrs`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Adrs {
    pub adrs: Vec<AdrInfo>,
}

/// One thing that happened in a project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiaryEntry {
    /// Unix seconds. With `day_only`, noon of that day in UTC, so it is the same day almost everywhere.
    pub at: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub day_only: bool,
    /// `started`, `done`, `waits`, `paused`, `decision` or `record`. One that a client does not know is shown as it came.
    pub kind: String,
    /// Why the card moved, what was decided, or the title of the file. Empty when nobody said more.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<i64>,
    /// The file that tells of it, inside the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// `GetDiary`, the last one first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diary {
    pub entries: Vec<DiaryEntry>,
    /// There are older ones.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
}

/// `ListProjectFiles`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectFiles {
    pub files: Vec<String>,
    /// There are more than were listed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
    /// What is not as it was committed, in order. Of an agent's copy: not as in the project when the agent began.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<(String, FileMark)>,
}

/// What happened to a file, or to some lines of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileMark {
    New,
    Changed,
    /// It is not there any more. Of lines: some were before the first of these.
    Gone,
}

/// `GetSourceFile`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceFile {
    pub text: String,
    /// The lines that are not as before, from 1, the last one included. None of a file that git does not follow yet.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<(u32, u32, FileMark)>,
    /// The text it had before, when lines of it changed. Additive in v1 (MOE-1506).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
}

/// `ListSavedViews`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedViews {
    pub views: Vec<SavedView>,
}

/// What an agent tried and saved (`view_save`), or a test Moe ran, without its steps: `GetSavedView` has them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SavedView {
    pub id: i64,
    pub session_id: String,
    pub title: String,
    pub by: String,
    /// Unix seconds.
    pub at: u64,
    /// Moe ran it, on this commit; else it is what the agent says.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ran: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub commit: String,
    pub steps: u32,
    #[serde(default)]
    pub failed: u32,
    /// The SHA-256 of the picture that says most: of the check that failed, else the last one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

/// `GetSavedView`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSteps {
    pub steps: Vec<SavedStep>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SavedStep {
    pub label: String,
    /// The SHA-256 of its picture, for `GetBlob`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// Passed, failed, or not a check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
    /// What went wrong, where it is in the project and how long it took (card MOE-1402). Left out of what was kept before. Additive in v1.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ms: Option<u32>,
}

/// `ListWorktrees`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worktrees {
    pub worktrees: Vec<Worktree>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worktree {
    /// The name of its folder: where it is on the disk is nobody else's.
    pub name: String,
    /// `None`: it is on no branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The last commit there: its first line, and when (Unix seconds).
    pub said: String,
    pub at: i64,
    /// It is the project itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub main: bool,
}

/// `FindSymbols`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Symbols {
    pub symbols: Vec<SymbolAt>,
    /// There are more than were listed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
}

/// One declaration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolAt {
    pub path: String,
    /// From 1.
    pub line: u32,
    /// The line it is declared in, as it is written.
    pub text: String,
}

/// Which sessions of the project `MigrateSessions` moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MigrateScope {
    All,
    /// The workers with work to finish.
    Workers,
    Orchestrator,
}

/// `MigrateSessions`: the sessions that are moving, by `session_id`. Empty when only the choice for new workers changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Migrating {
    pub sessions: Vec<String>,
}

/// What the user chose about a project's board on GitHub (ADR 0146).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GithubBoard {
    pub on: bool,
    /// `owner/repo`.
    pub repo: String,
    /// The number of the GitHub Project, one of the repository's owner. `None`: Moe creates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
    /// The GitHub logins whose changes there count. The repository's owner always does.
    #[serde(default)]
    pub people: Vec<String>,
}

/// `GetGithubBoard`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GithubStatus {
    pub board: GithubBoard,
    /// When a round last ended well, Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synced_at: Option<i64>,
    /// Why the last round did not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// `PreviewGithubBoard`: one line for each thing, none of it done.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GithubPreview {
    /// From Moe to GitHub.
    pub out: Vec<String>,
    /// From GitHub to Moe.
    pub back: Vec<String>,
    /// What stays where it is, and why: private data, a person who is not on the list, a card with a worker.
    pub held: Vec<String>,
}

/// The workers of one machine, over every project that runs on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineWorkers {
    /// Its name in the user's list; `local` is the host's own computer.
    pub machine: String,
    /// Workers at once; 0 is no limit.
    pub limit: u32,
    /// Workers building now.
    pub running: u32,
    /// The tasks that run there, and then the ones that wait for it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<MachineTask>,
    /// The projects whose workers and tasks go there. `None`: this Host is from before they were told (MOE-1233).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projects: Option<Vec<ProjectLoad>>,
    /// How busy it is. Only told of the host's own computer, the one it can look at without connecting anywhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    /// `macos` or `linux`, when the host knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
}

impl MachineWorkers {
    /// As the rules of what holds a worker look at it.
    pub fn load(&self) -> Machine<'_> {
        Machine { running: self.running, limit: self.limit, projects: self.projects.as_deref(), cpu_full: self.usage.is_some_and(|u| u.cpu_full) }
    }
}

/// A task on a machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineTask {
    /// Its name, with the code of its card.
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waits: bool,
    /// What it waits for (`moe_core::machines::task_wait`): `tasks`, `checks`, `processor`, `memory`, `disk`, `card` or `approval`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait: Option<String>,
    /// The project it is of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Seconds it has run. `None`: it waits, or this Host is from before they were told (MOE-1287).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secs: Option<i64>,
    /// How far it is, in hundredths, when it says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
}

/// `ListMachineWorkers`: the host's own computer first, then the listed machines by name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineWorkersList {
    pub machines: Vec<MachineWorkers>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a Host from before MOE-1233 says is still read, and is not taken for "no project".
    #[test]
    fn the_workers_of_an_older_host_are_read() {
        let old = r#"{"machines":[{"machine":"devbox","limit":6,"running":4,"tasks":[{"name":"test DEMO-7","waits":true}]}]}"#;
        let all: MachineWorkersList = serde_json::from_str(old).unwrap();
        let m = &all.machines[0];
        assert_eq!((&m.projects, m.usage, &m.system, &m.tasks[0].wait), (&None, None, &None, &None));
        assert_eq!(serde_json::to_string(&all).unwrap(), old, "and nothing is added when it is said again");
    }
}

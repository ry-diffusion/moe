//! The origin of a move: it packs the conversation, and alone decides whether it closes or is given up.

use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use moe_acp::AgentKind;
use moe_core::{Item, Transcript};
use moe_proto::MoveSide;
use moe_db::moves::{self, MOVED, Move, OUT, PACKED, PACKING, SETTLED, UNDONE};
use serde::{Deserialize, Serialize};

use super::package::{self, About, Kind, Sealed, Source};
use super::{Busy, Look, Place, Question, Receipt, Refused, Wait, closing, code, db, engine, host_id, on, question, relock, row, sha_of, step, take, text, work};
use crate::actor::HostHandle;
use crate::host::Host;
use crate::watchers;

/// What this side keeps. The two proofs are in no log and in no package.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Out {
    to: String,
    /// Who asked for it: a name of the connection, that says nothing of the person.
    by: String,
    /// Where it goes on there: for who leads it after the one that began.
    project: String,
    profile: Option<String>,
    close: String,
    undo: String,
    receipt: String,
    asked: Option<Question>,
    answer: Option<bool>,
    whole: bool,
    /// The commits the destination has.
    known: Vec<String>,
    top: PathBuf,
    sealed: Sealed,
    stays: Vec<String>,
    /// Why it was given up, when it was not the person who did.
    why: Option<String>,
}

/// The conversation as it is said in the package.
#[derive(Serialize, Deserialize)]
pub(super) struct Talk {
    pub title: String,
    pub title_locked: bool,
    pub level: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub perm_mode: String,
    pub last_activity: u64,
    /// Whether it works only by the script, when that was kept for it.
    pub script: Option<bool>,
    pub summary: String,
    pub transcript: Transcript,
}

/// An uploaded file in the transcript of a package: its name, and no folder.
pub(super) const UPLOAD: &str = "moe-upload:";

/// Where a conversation goes, and how, as who leads the move says it.
#[derive(Clone, Debug)]
pub struct Going {
    /// The name of who asks. Only they read the package.
    pub by: String,
    pub to: Look,
    /// The one of its projects.
    pub project: PathBuf,
    /// The account of the engine there.
    pub profile: Option<String>,
    /// The answer of the person, when they were asked or chose: all the engine remembers, or the summary.
    pub whole: Option<bool>,
}

/// What the window needs to know to ask the other computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub repository: String,
    pub agent: AgentKind,
    /// Who is signed in to the engine, when that is known. Only to be compared.
    pub account: Option<String>,
    /// The file the engine takes it up from is here.
    pub remembers: bool,
    /// The names of what would not go.
    pub stays: Vec<String>,
    /// About how much would go: its files, with what was said, before git leaves out what the other computer has.
    pub bytes: u64,
}

/// A conversation ready to be taken to the other computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    pub id: String,
    pub package: PathBuf,
    pub sealed: Sealed,
    /// Its engine takes it up as it was. If not, it goes with its summary.
    pub whole: bool,
    /// The names of what does not go.
    pub stays: Vec<String>,
}

/// The conversation, as the Host holds it.
struct Mine {
    key: String,
    agent: AgentKind,
    cwd: PathBuf,
    account: Option<PathBuf>,
    talk: Talk,
    label: String,
    /// What was said so far.
    said: Transcript,
}

impl Host {
    /// Whether nothing of `sid` is at work, and it is one that goes.
    fn may_leave(&self, sid: u64) -> Result<(), Refused> {
        let s = self.session(sid).ok_or(Refused::Unknown)?;
        if s.moving.is_some() {
            return Err(Refused::Already);
        }
        if s.role != "chat" || s.card_id.is_some() || s.parent.is_some() || s.contract.is_some() || Some(sid) == self.hub_id() || self.is_group_chat(s) {
            return Err(Refused::Stays);
        }
        if s.transcript_unreadable {
            return Err(Refused::Failed("the text of the conversation could not be read".into()));
        }
        let asks = |i: &Item| matches!(i, Item::Permission(p) if p.answer.is_none());
        let side = self.sides.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&sid).copied();
        let waits = [
            (Wait::Loading, !s.transcript_loaded),
            (Wait::Turn, s.working() || s.applying_model || s.idle_compacting || s.rewinding || s.leaving.is_some()),
            (Wait::Message, !s.queue.is_empty() || !s.queued.is_empty() || !s.send_slots.is_empty() || self.retries.get(&sid).is_some_and(|r| r.due.is_some())),
            (Wait::Question, s.t.items.iter().any(asks)),
            (Wait::Task, s.t.tasks_running() || crate::run_task::live_sessions().contains(&s.key)),
            (Wait::Terminal, self.terminals.lock().of.get(&sid).is_some_and(|tabs| !tabs.is_empty())),
            (Wait::Watch, self.watchers.iter().any(|w| w.state != watchers::State::Ended && matches!(&w.owner, watchers::Owner::Session { key } if *key == s.key))),
            (Wait::Helper, self.sessions.iter().any(|o| (o.parent == Some(sid) || side == Some(o.id)) && o.working())),
        ];
        let waits: Vec<Wait> = waits.into_iter().filter(|(_, is)| *is).map(|(w, _)| w).collect();
        if waits.is_empty() { Ok(()) } else { Err(Refused::Waits(waits)) }
    }

    fn mine(&self, sid: u64) -> Option<Mine> {
        let s = self.session(sid)?;
        Some(Mine {
            key: s.key.clone(),
            said: s.t.clone(),
            agent: s.agent,
            cwd: s.cwd.clone(),
            account: self.agent_profiles.iter().find(|p| Some(&p.id) == s.profile_id.as_ref()).map(|p| p.config_dir.clone()),
            label: crate::migrate::engine_label(s.agent, None, s.model.as_deref(), &s.models),
            talk: Talk {
                title: s.title.clone(),
                title_locked: s.title_locked,
                level: s.level.code().into(),
                model: s.model.clone(),
                effort: s.effort.clone(),
                perm_mode: s.perm_mode.clone(),
                last_activity: s.last_activity.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
                script: crate::script_only::kept(&s.key),
                summary: String::new(),
                transcript: Transcript::default(),
            },
        })
    }
}

/// What the person is told before `sid` goes, and what to ask the other computer. Refused when it may not go now; nothing changes.
pub async fn ask(h: &HostHandle, sid: u64) -> Result<Ask, Refused> {
    let (mine, place, at) = ready(h, sid).await?;
    work(move || {
        let stays = code::stays(&at.top).map_err(Refused::Git)?;
        let (file, rest) = weigh(&place, &at, &mine);
        let bytes = code::weigh(&at.top).map_err(Refused::Git)? + file.unwrap_or(0) + rest;
        let account = (place.account)(mine.agent, mine.account.as_deref());
        Ok(Ask { repository: at.repository, agent: mine.agent, account, remembers: file.is_some(), stays, bytes })
    })
    .await
}

/// The conversation `sid` and where it stands, when it may go now.
async fn ready(h: &HostHandle, sid: u64) -> Result<(Mine, Place, code::Standing), Refused> {
    if !on() {
        return Err(Refused::Off);
    }
    let mine = h.call_async("move_ask", move |host| host.may_leave(sid).and_then(|()| Ok((host.mine(sid).ok_or(Refused::Unknown)?, host.moving.place.clone()))));
    let (mine, place) = mine.await.ok_or_else(closing)??;
    let cwd = mine.cwd.clone();
    let at = work(move || code::standing(&cwd)).await?;
    Ok((mine, place, at))
}

/// What goes besides the code: the file of the engine, when it is found, and the text, the pictures and the uploaded files.
fn weigh(place: &Place, at: &code::Standing, mine: &Mine) -> (Option<u64>, u64) {
    let size = |p: &Path| p.metadata().map_or(0, |m| m.len());
    let token = mine.said.resume.as_deref();
    let engine = token.and_then(|t| engine::find(mine.agent, &place.engines.of(mine.agent, mine.account.as_deref()), &at.cwd(), t)).map(|(f, _)| size(&f));
    let mut seen = std::collections::HashSet::new();
    let pictures = mine.said.items.iter().flat_map(Item::pictures).filter(|p| seen.insert(p.sha256().to_string()));
    let pictures: u64 = pictures.filter_map(|p| crate::store::read("picture of a move", |db| db.get_blob(p.sha256())).flatten()).map(|b| b.len() as u64).sum();
    let given: u64 = std::fs::read_dir(crate::uploads::root(&place.data).join(&mine.key)).into_iter().flatten().flatten().map(|e| size(&e.path())).sum();
    (engine, pictures + given + serde_json::to_string(&mine.said).map_or(0, |t| t.len() as u64))
}

/// Begins: holds the conversation `sid` and packs it for the computer that said `to`.
pub async fn leave(h: &HostHandle, sid: u64, going: Going) -> Result<Left, Refused> {
    leave_telling(h, sid, going, ()).await
}

/// The same. `begins` goes when it is known, and written down, whether it leaves.
pub(super) async fn leave_telling<T: Send>(h: &HostHandle, sid: u64, going: Going, begins: T) -> Result<Left, Refused> {
    let Going { by, to, project, profile, whole } = going;
    let (mine, place, at) = ready(h, sid).await?;
    if to.repository != at.repository || !to.projects.contains(&project) {
        return Err(Refused::OtherRepository);
    }
    if !package::is_hex(&to.host, 32) || to.host == host_id().await? {
        return Err(Refused::NotForHere);
    }
    let (agent, account) = (mine.agent, mine.account.clone());
    let here = work(move || (place.account)(agent, account.as_deref())).await;
    let asked = to.engine.then(|| question(here.as_deref(), to.account.as_deref())).flatten();
    let goes = match (to.engine, asked, whole) {
        (false, _, _) => false,
        (true, Some(q), None) => return Err(Refused::Account(q)),
        (true, _, answer) => answer.unwrap_or(true),
    };
    let id = moe_mcp::new_token();
    let (place, busy) = take(h, &id).await?;
    let secret = moe_mcp::new_token;
    let project = project.display().to_string();
    let out = Out { by, project, profile, to: to.host, close: secret(), undo: secret(), receipt: secret(), asked, answer: whole, whole: goes, known: to.commits, top: at.top, ..Out::default() };
    // From here on nothing is sent to it. Who asked at the same time finds it held.
    h.call_async("move_hold", move |host| {
        host.may_leave(sid)?;
        if let Some(s) = host.session_mut(sid) {
            s.moving = Some(super::Lock::Leaving);
        }
        host.halt_session(sid);
        Ok(())
    })
    .await
    .ok_or_else(closing)??;
    let m = Move { id: id.clone(), side: OUT.into(), session_key: mine.key.clone(), state: PACKING.into(), body: text(&out), ..Move::default() };
    let begun = db("a move begins", move |db| db.move_start(&m)).await;
    if !matches!(begun, Ok(true)) {
        relock(h, &mine.key).await?;
        begun?;
        return Err(Refused::Already);
    }
    drop(begins);
    tracing::info!(id, sid, whole = goes, "a conversation goes to another computer");
    place.step("held")?;
    pack(h, &place, &busy, &id).await
}

/// Packs again what was being packed when Moe fell. Of what is packed, the same answer as when it was.
pub async fn pack_again(h: &HostHandle, id: &str) -> Result<Left, Refused> {
    let (place, busy) = take(h, id).await?;
    pack(h, &place, &busy, id).await
}

async fn pack(h: &HostHandle, place: &Place, _busy: &Busy, id: &str) -> Result<Left, Refused> {
    let m = row(id, OUT).await?.ok_or(Refused::Unknown)?;
    match m.state.as_str() {
        PACKING => {}
        PACKED => {
            let (out, package): (Out, _) = (super::body(&m)?, place.outbox(id));
            if package.metadata().map_or(0, |f| f.len()) != out.sealed.size {
                return Err(Refused::Failed("the package is gone: give the move up, and begin another".into()));
            }
            return Ok(Left { id: id.into(), package, sealed: out.sealed, whole: out.whole, stays: out.stays });
        }
        _ => return Err(Refused::State(m.state)),
    }
    match pack_it(h, place, m.clone()).await {
        Err(e) if e.undoes() => {
            tracing::warn!(id, error = %e, "the conversation was not packed; it stays");
            let out = Out { why: Some(e.to_string()), ..super::body(&m)? };
            undo(h, place, &[PACKING], m, &out).await?;
            Err(e)
        }
        r => r,
    }
}

async fn pack_it(h: &HostHandle, place: &Place, m: Move) -> Result<Left, Refused> {
    let mut out: Out = super::body(&m)?;
    let key = m.session_key.clone();
    let mine = h.call_async("move_mine", move |host| host.sessions.iter().find(|s| s.key == key).map(|s| s.id).and_then(|sid| host.mine(sid)));
    let mut mine = mine.await.ok_or_else(closing)?.ok_or(Refused::Unknown)?;
    let key = m.session_key.clone();
    work(move || stopped(&key)).await?;
    // After the save the halt asked for: all that was said is in it.
    let key = m.session_key.clone();
    let loaded = db("the conversation that goes", move |db| crate::store::load_transcripts(db, &[key])).await?;
    let transcript = loaded.into_iter().next().and_then(|l| l.t.ok()).ok_or_else(|| Refused::Failed("the text of the conversation could not be read".into()))?;
    mine.talk.transcript = transcript;
    let (p, moved) = (place.clone(), m.clone());
    let (out, left) = work(move || build(&p, &moved, &mut out, mine).map(|left| (out, left))).await?;
    step(&[PACKING], &Move { state: PACKED.into(), body: text(&out), ..m }).await?;
    tracing::info!(id = left.id, bytes = left.sealed.size, stays = left.stays.len(), whole = left.whole, "the conversation is packed");
    place.step("packed")?;
    Ok(left)
}

/// Waits for the agent of `key` to be gone: it writes the file of the engine until it is.
fn stopped(key: &str) -> Result<(), Refused> {
    let end = Instant::now() + Duration::from_secs(20);
    while moe_acp::hold::alive(key) {
        if Instant::now() > end {
            return Err(Refused::Failed("the agent of the conversation did not stop".into()));
        }
        moe_acp::hold::kill(key);
    }
    Ok(())
}

fn build(place: &Place, m: &Move, out: &mut Out, mine: Mine) -> Result<Left, Refused> {
    let failed = |e: std::io::Error| Refused::Failed(format!("the package was not written: {e}"));
    let id = m.id.as_str();
    package::private_dir(&place.dir()).map_err(failed)?;
    place.clear(id, &[]);
    let at = code::standing(&mine.cwd)?;
    let bundle = place.scratch(id, "code");
    let (code, stays) = code::pack(&at, id, &out.known, &bundle)?;
    place.step("code")?;

    let mut parts = vec![];
    let Mine { key, agent, account, mut talk, label, .. } = mine;
    let token = talk.transcript.resume.clone().filter(|_| out.whole);
    let file = token.as_deref().and_then(|t| engine::find(agent, &place.engines.of(agent, account.as_deref()), &at.cwd(), t));
    let file = file.and_then(|(file, name)| match engine::ready(agent, &file, &place.scratch(id, "engine")) {
        Ok(file) => Some((file, name)),
        Err(e) => {
            tracing::warn!(id, error = %e, "the file of the engine cannot go; the summary goes");
            None
        }
    });
    out.whole = file.is_some();
    if let Some((file, name)) = file {
        parts.push((Kind::Engine, name, String::new(), Source::File(file)));
    }
    let to = format!("{} on another computer", agent.name());
    talk.summary = moe_core::migrate::build_handoff(&talk.transcript, &label, &to, crate::migrate::git_state_summary(&at.top).as_deref(), None, false);
    uploads(&place.data, &key, &mut talk.transcript, &mut parts);
    let mut seen = std::collections::HashSet::new();
    for p in talk.transcript.items.iter().flat_map(Item::pictures).filter(|p| seen.insert(p.sha256().to_string())) {
        // One the store lost is as lost here as it will be there.
        if crate::store::read("picture of a move", |db| db.get_blob(p.sha256())).flatten().is_some() {
            parts.push((Kind::Picture, p.sha256().into(), p.mime.clone(), Source::Picture(p.sha256().into())));
        }
    }
    let about = About {
        id: id.into(),
        to: out.to.clone(),
        key,
        repository: at.repository.clone(),
        engine: agent.code().into(),
        token: token.filter(|_| out.whole),
        asked: out.asked,
        answer: out.answer,
        close: sha_of(&out.close),
        undo: sha_of(&out.undo),
        receipt: out.receipt.clone(),
        code,
        stays: stays.clone(),
    };
    parts.push((Kind::Talk, String::new(), String::new(), Source::Bytes(serde_json::to_vec(&talk).map_err(|e| failed(e.into()))?)));
    parts.push((Kind::Code, String::new(), String::new(), Source::File(bundle)));
    let package = place.outbox(id);
    let sealed = package::seal(&package, about, &parts).map_err(failed)?;
    place.clear(id, std::slice::from_ref(&package));
    place.step("sealed")?;
    (out.sealed, out.stays, out.known) = (sealed.clone(), stays.clone(), vec![]);
    Ok(Left { id: id.into(), package, sealed, whole: out.whole, stays })
}

/// The files the person gave to the conversation, by name, and its messages saying only that name.
fn uploads(data: &Path, key: &str, t: &mut Transcript, parts: &mut Vec<(Kind, String, String, Source)>) {
    let folder = crate::uploads::root(data).join(key);
    for item in &mut t.items {
        let Item::User { files, .. } = item else { continue };
        for f in files {
            let Some(name) = Path::new(&f.path).strip_prefix(&folder).ok().and_then(Path::to_str).filter(|n| package::plain_name(n)).map(str::to_string) else { continue };
            let file = folder.join(&name);
            if !file.symlink_metadata().is_ok_and(|m| m.is_file()) {
                continue;
            }
            if !parts.iter().any(|(k, n, _, _)| *k == Kind::Upload && *n == name) {
                parts.push((Kind::Upload, name.clone(), String::new(), Source::File(file)));
            }
            f.path = format!("{UPLOAD}{name}");
        }
    }
}

/// At most this much of a package is read, or written, at once.
pub const PIECE: usize = moe_proto::MOVE_PIECE;

/// The bytes of the package from `offset`, for `by`, who began the move. Nothing at its end.
pub async fn read(h: &HostHandle, id: &str, by: &str, offset: u64) -> Result<Vec<u8>, Refused> {
    let (place, _busy) = take(h, id).await?;
    let m = row(id, OUT).await?.ok_or(Refused::Unknown)?;
    let out: Out = super::body(&m)?;
    if out.by.is_empty() || out.by != by {
        return Err(Refused::NotYours);
    }
    if m.state != PACKED {
        return Err(Refused::State(m.state));
    }
    if offset > out.sealed.size {
        return Err(Refused::Package("it ends before that".into()));
    }
    let at = place.outbox(id);
    work(move || {
        let mut piece = vec![];
        let mut file = std::fs::File::open(at)?;
        file.seek(SeekFrom::Start(offset))?;
        file.take(PIECE as u64).read_to_end(&mut piece)?;
        Ok(piece)
    })
    .await
    .map_err(|e: std::io::Error| Refused::Failed(format!("the package could not be read: {e}")))
}

/// The side of the origin, for who leads the move: where it goes, what its package is, and whether `by` began it.
pub(super) fn said(m: &Move, by: &str, side: MoveSide) -> MoveSide {
    let Ok(Out { to, project, profile, sealed, by: began, .. }) = super::body::<Out>(m) else { return side };
    MoveSide { to, project, profile, size: sealed.size, sha256: sealed.sha256, mine: !began.is_empty() && began == by, ..side }
}

/// The destination has all of it: from here on the conversation is over there. The proof opens it.
pub async fn close(h: &HostHandle, id: &str, receipt: &Receipt) -> Result<String, Refused> {
    let (place, _busy) = take(h, id).await?;
    let m = row(id, OUT).await?.ok_or(Refused::Unknown)?;
    let out: Out = super::body(&m)?;
    if receipt.id != id || receipt.proof != out.receipt || receipt.sha256 != out.sealed.sha256 || !crate::uploads::is_key(&receipt.key) {
        return Err(Refused::Proof);
    }
    match m.state.as_str() {
        PACKED => {}
        MOVED | SETTLED if receipt.key == m.other_key => return Ok(out.close),
        MOVED | SETTLED => return Err(Refused::Proof),
        _ => return Err(Refused::State(m.state)),
    }
    let moved = Move { state: MOVED.into(), other_key: receipt.key.clone(), ..m };
    step(&[PACKED], &moved).await?;
    tracing::info!(id, "the conversation moved");
    place.step("closed")?;
    ended(h, &place, moved).await?;
    Ok(out.close)
}

/// The destination said it opened.
pub async fn settled(h: &HostHandle, id: &str) -> Result<(), Refused> {
    let (_, _busy) = take(h, id).await?;
    let m = row(id, OUT).await?.ok_or(Refused::Unknown)?;
    match m.state.as_str() {
        SETTLED => Ok(()),
        MOVED => step(&[MOVED], &Move { state: SETTLED.into(), ..m }).await,
        _ => Err(Refused::State(m.state)),
    }
}

/// The conversation stays. The proof lets the destination drop what it has.
pub async fn give_up(h: &HostHandle, id: &str) -> Result<String, Refused> {
    let (place, _busy) = take(h, id).await?;
    let m = row(id, OUT).await?.ok_or(Refused::Unknown)?;
    let out: Out = super::body(&m)?;
    match m.state.as_str() {
        UNDONE => {}
        PACKING | PACKED => undo(h, &place, &[PACKING, PACKED], m, &out).await?,
        _ => return Err(Refused::State(m.state)),
    }
    Ok(out.undo)
}

async fn undo(h: &HostHandle, place: &Place, from: &'static [&'static str], m: Move, out: &Out) -> Result<(), Refused> {
    let undone = Move { state: UNDONE.into(), body: text(out), ..m };
    step(from, &undone).await?;
    tracing::info!(id = undone.id, "the conversation stays here");
    place.step("undone")?;
    ended(h, place, undone).await
}

/// After the end is written down: the lock is as it says, and nothing of it stays on the disk. What fails here is done when Moe opens.
async fn ended(h: &HostHandle, place: &Place, m: Move) -> Result<(), Refused> {
    relock(h, &m.session_key).await?;
    let (place, id) = (place.clone(), m.id.clone());
    if work(move || tidy(&place, &m)).await {
        let _ = db("a move is clean", move |db| db.move_clean(&id, OUT)).await;
    }
    Ok(())
}

/// Deletes the package and the hidden ref of a move that ended. True when nothing is left.
pub(super) fn tidy(place: &Place, m: &Move) -> bool {
    if matches!(m.state.as_str(), moves::PACKING | moves::PACKED) {
        return false;
    }
    let Ok(out) = super::body::<Out>(m) else { return false };
    let _one = super::TIDY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let files = place.clear(&m.id, &[]);
    files && (!out.top.is_dir() || code::drop_ref(&out.top, &m.id).is_ok())
}

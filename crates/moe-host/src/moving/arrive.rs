//! The destination of a move: it puts the conversation in its places, and opens it only with the proof that the origin stopped.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use moe_acp::AgentKind;
use moe_core::{Item, Level};
use moe_db::moves::{ARRIVING, IN, Move, OPEN, UNDONE, WAITING};
use serde::{Deserialize, Serialize};

use super::leave::{Talk, UPLOAD};
use super::package::{self, Code, Kind, Package, Sealed};
use super::{Place, Question, Refused, closing, code, db, engine, host_id, on, relock, row, sha_of, step, take, text, work};
use crate::actor::HostHandle;
use crate::session::Session;
use crate::{store, uploads};

/// One conversation arrives at a time: the next one chooses its branch when this one has its own.
static ONE: smol::lock::Mutex<()> = smol::lock::Mutex::new(());

/// Left free on the disk, over what the conversation takes.
const MARGIN: u64 = 256 * 1024 * 1024;

/// What this computer is to a conversation that wants to come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub host: String,
    pub repository: String,
    /// The projects here of its repository.
    pub projects: Vec<PathBuf>,
    /// The commits all of them have, so that only the others come, whichever is chosen.
    pub commits: Vec<String>,
    /// Its engine is here.
    pub engine: bool,
    /// Who is signed in to it. Only to be compared.
    pub account: Option<String>,
    pub free: Option<u64>,
}

/// A package that was put in [`Place::inbox`].
#[derive(Clone, Debug)]
pub struct Bring {
    pub id: String,
    pub sealed: Sealed,
    /// The project of this computer it goes on in.
    pub project: PathBuf,
    /// The account of the engine, or the one of always.
    pub profile: Option<String>,
    /// With its summary, though the file of the engine came.
    pub words: bool,
}

/// All of it is here, and waits. It is for the origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub id: String,
    /// The key the conversation has here.
    pub key: String,
    pub sha256: String,
    pub proof: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct EngineFile {
    dir: PathBuf,
    file: PathBuf,
    sha256: String,
}

/// What this side keeps: all it will write is in here before the first write.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Plan {
    sha256: String,
    receipt: String,
    close: String,
    undo: String,
    asked: Option<Question>,
    answer: Option<bool>,
    project: PathBuf,
    dir: PathBuf,
    branch: Option<String>,
    code: Code,
    engine: Option<EngineFile>,
    stays: Vec<String>,
    /// How many messages it had, and what its agent is told with the next.
    said: usize,
    note: String,
}

/// What the agent of a conversation that opened is told with the first message here.
pub(super) fn told(body: &str) -> Option<(usize, Arc<str>)> {
    let plan: Plan = serde_json::from_str(body).ok()?;
    (!plan.note.is_empty()).then(|| (plan.said, plan.note.into()))
}

fn receipt(m: &Move, plan: &Plan) -> Receipt {
    Receipt { id: m.id.clone(), key: m.session_key.clone(), sha256: plan.sha256.clone(), proof: plan.receipt.clone() }
}

/// What a conversation of `repository`, with `agent`, finds here. Nothing changes.
pub async fn look(h: &HostHandle, repository: &str, agent: AgentKind, profile: Option<&str>) -> Result<Look, Refused> {
    if !on() {
        return Err(Refused::Off);
    }
    let (host, repository, profile) = (host_id().await?, repository.to_string(), profile.map(str::to_string));
    let here = h.call_async("move_look", move |h| (h.projects.clone(), h.agent_profiles.iter().find(|p| Some(&p.id) == profile.as_ref()).map(|p| p.config_dir.clone()), h.moving.place.clone()));
    let (projects, dir, place) = here.await.ok_or_else(closing)?;
    Ok(work(move || {
        let projects: Vec<PathBuf> = projects.into_iter().filter(|p| crate::repository::repository_of(p).as_ref() == Some(&repository)).collect();
        let commits = code::shared_tips(&projects);
        let engine = (place.has)(agent);
        Look { host, repository, projects, commits, engine, account: (place.account)(agent, dir.as_deref()), free: (place.free)(&place.data) }
    })
    .await)
}

/// Writes `piece` in the package of `size` bytes that arrives, when it begins where the last one ended. Says how much of it is here.
pub async fn put(h: &HostHandle, id: &str, offset: u64, size: u64, piece: Vec<u8>) -> Result<u64, Refused> {
    let (place, _busy) = take(h, id).await?;
    match row(id, IN).await? {
        Some(m) if m.state != ARRIVING => return Err(Refused::State(m.state)),
        None if !on() => return Err(Refused::Off),
        _ => {}
    }
    let id = id.to_string();
    work(move || write_piece(&place, &id, offset, size, &piece)).await
}

fn write_piece(place: &Place, id: &str, offset: u64, size: u64, piece: &[u8]) -> Result<u64, Refused> {
    let failed = |e: std::io::Error| Refused::Failed(format!("the package was not written: {e}"));
    let at = place.inbox(id);
    let here = match at.symlink_metadata() {
        Ok(m) if !m.is_file() => return Err(Refused::Package("there is something else in its place".into())),
        // It is of another try.
        Ok(m) if m.len() > size => {
            std::fs::remove_file(&at).map_err(failed)?;
            0
        }
        Ok(m) => m.len(),
        Err(_) => 0,
    };
    if piece.is_empty() || offset != here {
        return Ok(here);
    }
    if piece.len() > super::leave::PIECE || here + piece.len() as u64 > size {
        return Err(Refused::Package("a piece is bigger than it may be".into()));
    }
    // The first is refused when all of it would not fit, unpacked; the others, when the disk filled meanwhile.
    let needs = if here == 0 { size.saturating_mul(3) } else { piece.len() as u64 }.saturating_add(MARGIN);
    if let Some(free) = (place.free)(&place.data).filter(|free| *free < needs) {
        return Err(Refused::NoRoom { needs, free });
    }
    package::private_dir(&place.dir()).map_err(failed)?;
    let mut file = if at.exists() { std::fs::OpenOptions::new().append(true).open(&at) } else { package::private_file(&at) }.map_err(failed)?;
    file.write_all(piece).map_err(failed)?;
    Ok(here + piece.len() as u64)
}

/// A package that was not as it should be is carried again from its beginning.
pub(super) async fn discard(h: &HostHandle, id: &str) {
    if let Ok((place, _busy)) = take(h, id).await {
        let at = place.inbox(id);
        let _ = work(move || std::fs::remove_file(at)).await;
    }
}

/// Puts the conversation of a package in its places. It waits there, held, until [`open`].
pub async fn receive(h: &HostHandle, b: Bring) -> Result<Receipt, Refused> {
    let (place, _busy) = take(h, &b.id).await?;
    let _one = ONE.lock().await;
    if let Some(m) = row(&b.id, IN).await? {
        let plan: Plan = super::body(&m)?;
        match m.state.as_str() {
            WAITING | OPEN if plan.sha256 == b.sealed.sha256 => {
                // Moe fell after it was kept, and before the package was deleted.
                let given = receipt(&m, &plan);
                work(move || tidy(&place, &m, &[])).await;
                return Ok(given);
            }
            ARRIVING => forget(&place, m, plan).await?,
            _ => return Err(Refused::State(m.state)),
        }
    } else if !on() {
        return Err(Refused::Off);
    }
    let (me, profile) = (host_id().await?, b.profile.clone());
    let here = h.call_async("move_receive", move |h| {
        let account = profile.as_ref().map(|id| h.agent_profiles.iter().find(|p| p.id == *id).cloned());
        (h.projects.clone(), account)
    });
    let (projects, account) = here.await.ok_or_else(closing)?;
    if !projects.contains(&b.project) {
        return Err(Refused::OtherRepository);
    }
    let account = match account {
        Some(None) => return Err(Refused::Unknown),
        Some(Some(p)) => Some(p),
        None => None,
    };
    let (p, bring) = (place.clone(), b.clone());
    let (package, talk, mut s, mut plan) = work(move || plan_it(&p, &bring, &me, account.as_ref())).await?;
    let m = Move { id: b.id.clone(), side: IN.into(), session_key: s.key.clone(), other_key: package.about.key.clone(), state: ARRIVING.into(), body: text(&plan), ..Move::default() };
    let begun = m.clone();
    if !db("a move arrives", move |db| db.move_start(&begun)).await? {
        return Err(Refused::Busy);
    }
    tracing::info!(id = b.id, bytes = b.sealed.size, whole = plan.engine.is_some(), "a conversation arrives");
    let done = async {
        place.step("arriving")?;
        let (p, id, written) = (place.clone(), b.id.clone(), plan.clone());
        let (pictures, files) = work(move || write_it(&p, &id, package, &written, &m.session_key)).await?;
        if let Some(on) = talk.script {
            crate::script_only::keep(&s.key, on);
        }
        finish(&mut s, &mut plan, talk, &files);
        let waiting = Move { id: b.id.clone(), side: IN.into(), session_key: s.key.clone(), other_key: m.other_key.clone(), state: WAITING.into(), body: text(&plan), ..Move::default() };
        let (row, slices) = store::whole_row(&s);
        let kept = waiting.clone();
        // On the writer's thread, which also deletes the pictures nobody has.
        let is = db("a conversation arrived", move |db| {
            let blobs: Vec<(&str, &str, &[u8])> = pictures.iter().map(|(h, m, b)| (h.as_str(), m.as_str(), b.as_slice())).collect();
            db.move_arrived(&kept, &row, &slices, &blobs)
        });
        if !is.await? {
            return Err(Refused::Busy);
        }
        place.step("kept")?;
        Ok(waiting)
    }
    .await;
    let waiting = match done {
        Ok(w) => w,
        Err(e) => {
            if e.undoes() && let Some(m) = row(&b.id, IN).await?.filter(|m| m.state == ARRIVING) {
                tracing::warn!(id = b.id, error = %e, "the conversation did not arrive; what was written is taken back");
                let mut plan: Plan = super::body(&m)?;
                // Somebody put it there while this was written.
                if e == Refused::EngineFileThere {
                    plan.engine = None;
                }
                forget(&place, m, plan).await?;
            }
            return Err(e);
        }
    };
    let project = plan.project.clone();
    let trees = work(move || crate::projects::list_worktrees(&project)).await;
    let (project, key) = (plan.project.clone(), s.key.clone());
    h.call_async("move_arrived", move |host| {
        s.moving = Some(super::Lock::Waiting);
        s.id = host.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        s.models = host.models_for(s.agent).into();
        host.adopt_session(s);
        host.worktrees_found(project, trees);
    })
    .await
    .ok_or_else(closing)?;
    tracing::info!(id = b.id, key, "the conversation arrived, and waits");
    let w = waiting.clone();
    work(move || tidy(&place, &w, &[])).await;
    Ok(receipt(&waiting, &plan))
}

/// Looks at all of the package, and decides where everything goes. Nothing of the conversation is written.
fn plan_it(place: &Place, b: &Bring, me: &str, account: Option<&crate::accounts::AgentProfile>) -> Result<(Package, Talk, Session, Plan), Refused> {
    let bad = |why: &str| Refused::Package(why.to_string());
    let failed = |e: std::io::Error| Refused::Failed(format!("the folder of Moe cannot be written: {e}"));
    let mut package = Package::open(&place.inbox(&b.id), &b.sealed)?;
    let about = package.about.clone();
    if about.to != me {
        return Err(Refused::NotForHere);
    }
    if about.id != b.id || ![&about.close, &about.undo].into_iter().all(|p| package::is_hex(p, 64)) || !package::is_hex(&about.receipt, 32) {
        return Err(bad("it is of another move"));
    }
    code::check(&about.code)?;
    if crate::repository::repository_of(&b.project).as_deref() != Some(about.repository.as_str()) {
        return Err(Refused::OtherRepository);
    }
    let agent = AgentKind::from_code(&about.engine).ok_or_else(|| bad("its engine is not one this Moe knows"))?;
    if account.is_some_and(|a| a.agent_kind() != Some(agent)) {
        return Err(Refused::Unknown);
    }
    let talk = package.find(Kind::Talk).ok_or_else(|| bad("it has no conversation"))?;
    let talk: Talk = serde_json::from_slice(&package.bytes(talk)?).map_err(|_| bad("its conversation does not read"))?;

    let trees = place.data.join("worktrees").join(crate::orchestra::project_slug(&b.project));
    std::fs::create_dir_all(&trees).map_err(failed)?;
    let dir = trees.canonicalize().map_err(failed)?.join(format!("move-{}", b.id));
    if dir.symlink_metadata().is_ok() {
        return Err(Refused::Failed("there is a folder in the place of its working copy".into()));
    }
    let cwd = about.code.inside.split('/').filter(|p| !p.is_empty()).fold(dir.clone(), |d, p| d.join(p));

    let file = match (package.find(Kind::Engine), &about.token) {
        (Some(i), Some(token)) if !b.words && (place.has)(agent) => {
            let (part, _) = package.parts[i].clone();
            let mut all = tempfile_of(place, &b.id, "look").map_err(failed)?;
            package.copy(i, &mut all.1)?;
            let says = std::fs::File::open(&all.0).and_then(|f| engine::says(agent, f, token));
            let _ = std::fs::remove_file(&all.0);
            if !says.map_err(failed)? {
                return Err(bad("the file of its engine is of another conversation"));
            }
            let folder = place.engines.of(agent, account.map(|a| a.config_dir.as_path()));
            let at = engine::place(agent, &folder, &cwd, token, &part.name);
            if at.is_none() && agent != AgentKind::Claude {
                return Err(bad("the file of its engine has a name no engine gives"));
            }
            at.map(|file| EngineFile { dir: folder, file, sha256: part.sha256 })
        }
        _ => None,
    };
    if file.as_ref().is_some_and(|f| f.file.symlink_metadata().is_ok()) {
        return Err(Refused::EngineFileThere);
    }

    // The package is unpacked beside itself, and git keeps its own copy of the code.
    let needs = b.sealed.size.saturating_mul(3).saturating_add(about.code.bytes).saturating_add(MARGIN);
    if let Some(free) = (place.free)(&place.data).filter(|free| *free < needs) {
        return Err(Refused::NoRoom { needs, free });
    }

    let level = Level::ALL.into_iter().find(|l| l.code() == talk.level).unwrap_or_default();
    let branch = code::branch_for(&b.project, about.code.branch.as_deref(), &b.id);
    let mut s = Session::new(0, agent, cwd, level);
    s.profile_id = account.map(|a| a.id.clone());
    s.branch_name = branch.clone();
    let plan = Plan {
        sha256: b.sealed.sha256.clone(),
        receipt: about.receipt,
        close: about.close,
        undo: about.undo,
        asked: about.asked,
        answer: about.answer,
        project: b.project.clone(),
        dir,
        branch,
        code: about.code,
        engine: file,
        stays: about.stays,
        ..Plan::default()
    };
    Ok((package, talk, s, plan))
}

fn tempfile_of(place: &Place, id: &str, what: &str) -> std::io::Result<(PathBuf, std::fs::File)> {
    let at = place.scratch(id, what);
    let _ = std::fs::remove_file(&at);
    Ok((at.clone(), package::private_file(&at)?))
}

/// A picture: its hash, its kind and its bytes.
type Picture = (String, String, Vec<u8>);

/// The code, the file of the engine and the uploaded files, each in its place. The pictures come back, to be kept with the conversation.
fn write_it(place: &Place, id: &str, mut package: Package, plan: &Plan, key: &str) -> Result<(Vec<Picture>, HashMap<String, PathBuf>), Refused> {
    let failed = |e: std::io::Error| Refused::Failed(format!("the conversation was not written: {e}"));
    let i = package.find(Kind::Code).ok_or_else(|| Refused::Package("it has no code".into()))?;
    let (bundle, mut to) = tempfile_of(place, id, "code").map_err(failed)?;
    package.copy(i, &mut to)?;
    to.sync_all().map_err(failed)?;
    code::fetch(&plan.project, &bundle, id, &plan.code)?;
    place.step("fetched")?;
    code::lay(&plan.project, &plan.dir, plan.branch.as_deref(), id, &plan.code)?;
    let _ = std::fs::remove_file(&bundle);
    let cwd = plan.code.inside.split('/').filter(|p| !p.is_empty()).fold(plan.dir.clone(), |d, p| d.join(p));
    // Git keeps no empty folder.
    std::fs::create_dir_all(&cwd).map_err(failed)?;
    if cwd.canonicalize().map_err(failed)? != cwd {
        return Err(Refused::Git("the folder of the conversation leads out of its working copy".into()));
    }
    place.step("laid")?;
    if let Some(f) = &plan.engine {
        let i = package.find(Kind::Engine).ok_or_else(|| Refused::Package("it has no file of the engine".into()))?;
        engine::put(&mut package, i, &f.dir, &f.file, id)?;
    }
    place.step("remembered")?;
    let folder = uploads::root(&place.data).join(key);
    let (mut pictures, mut files) = (vec![], HashMap::new());
    for i in 0..package.parts.len() {
        let part = package.parts[i].0.clone();
        match part.kind {
            Kind::Upload => {
                package::private_dir(&folder).map_err(failed)?;
                let at = folder.join(&part.name);
                let mut to = package::private_file(&at).map_err(failed)?;
                package.copy(i, &mut to)?;
                files.insert(part.name, at);
            }
            // shortcut: all of them are in memory at once; keep them one by one if a conversation with gigabytes of pictures is seen.
            Kind::Picture => pictures.push((part.name, part.mime, package.bytes(i)?)),
            _ => {}
        }
    }
    place.step("uploaded")?;
    Ok((pictures, files))
}

/// The conversation as it goes on here.
fn finish(s: &mut Session, plan: &mut Plan, talk: Talk, files: &HashMap<String, PathBuf>) {
    let known = |m: &String| moe_core::permrules::MODES.contains(&m.as_str());
    s.title = talk.title;
    s.title_locked = talk.title_locked;
    s.model = talk.model;
    s.effort = talk.effort;
    s.choice_dirty = true;
    s.perm_mode = Some(talk.perm_mode).filter(known).unwrap_or_else(|| "default".into());
    s.last_activity = UNIX_EPOCH + Duration::from_secs(talk.last_activity.min(u64::from(u32::MAX)));
    s.t = talk.transcript;
    for item in &mut s.t.items {
        if let Item::User { files: given, .. } = item {
            for f in given {
                if let Some(at) = f.path.strip_prefix(UPLOAD).and_then(|name| files.get(name)) {
                    f.path = at.display().to_string();
                }
            }
        }
    }
    if plan.engine.is_none() {
        s.t.resume = None;
    }
    plan.said = super::said(&s.t);
    let on = plan.branch.as_ref().map_or_else(String::new, |b| format!(", on the branch `{b}`"));
    let mut note = format!(
        "[moe] This conversation came from another computer, and goes on in this one. Its folder is now `{}`{on}: paths of before are of the other computer. What was not committed there came, and is not staged. Nothing that ran there runs here.",
        s.cwd.display()
    );
    if !plan.stays.is_empty() {
        const NAMED: usize = 40;
        let named = plan.stays.iter().take(NAMED).map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ");
        let more = plan.stays.len().saturating_sub(NAMED);
        note.push_str(&format!(" These did not come, because git ignores them or they are repositories of their own: {named}{}.", if more > 0 { format!(" and {more} more") } else { String::new() }));
    }
    plan.note = if plan.engine.is_none() { format!("{}\n\n{note}", talk.summary) } else { note };
}

/// The origin stopped, and `proof` says so: the conversation goes on here.
pub async fn open(h: &HostHandle, id: &str, proof: &str) -> Result<(), Refused> {
    let (place, _busy) = take(h, id).await?;
    let m = row(id, IN).await?.ok_or(Refused::Unknown)?;
    let plan: Plan = super::body(&m)?;
    match m.state.as_str() {
        WAITING | OPEN if sha_of(proof) != plan.close => return Err(Refused::Proof),
        WAITING => {}
        OPEN => return Ok(()),
        _ => return Err(Refused::State(m.state)),
    }
    let m = Move { state: OPEN.into(), ..m };
    step(&[WAITING], &m).await?;
    tracing::info!(id, "the conversation goes on here");
    place.step("open")?;
    relock(h, &m.session_key).await?;
    ended(place, m).await;
    Ok(())
}

async fn ended(place: Place, m: Move) {
    let id = m.id.clone();
    let Ok(rows) = db("moves", |db| db.moves()).await else { return };
    if work(move || tidy(&place, &m, &rows)).await {
        let _ = db("a move is clean", move |db| db.move_clean(&id, IN)).await;
    }
}

/// Lets go of the conversation. One that waits needs the proof that the origin took it back. The folder comes back when it stays, because
/// somebody changed it.
pub async fn give_up_there(h: &HostHandle, id: &str, proof: &str) -> Result<Option<PathBuf>, Refused> {
    let (place, _busy) = take(h, id).await?;
    let Some(m) = row(id, IN).await? else {
        // It never began to arrive. Its package may be here.
        let id = id.to_string();
        work(move || place.clear(&id, &[])).await;
        return Ok(None);
    };
    let plan: Plan = super::body(&m)?;
    match m.state.as_str() {
        WAITING | UNDONE if sha_of(proof) != plan.undo => return Err(Refused::Proof),
        WAITING => {}
        ARRIVING => {
            let at = place.clone();
            forget(&place, m, plan).await?;
            let id = id.to_string();
            work(move || at.clear(&id, &[])).await;
            return Ok(None);
        }
        UNDONE => {
            // Cleaned once: what is in those places now is of another move.
            if m.leftovers {
                ended(place, m).await;
            }
            return Ok(Some(plan.dir).filter(|d| d.is_dir()));
        }
        _ => return Err(Refused::State(m.state)),
    }
    let m = Move { state: UNDONE.into(), ..m };
    let gone = m.clone();
    if !db("a move is undone", move |db| db.move_dropped(&gone)).await? {
        return Err(Refused::Busy);
    }
    tracing::info!(id, "the conversation that waited was let go");
    place.step("dropped")?;
    let key = m.session_key.clone();
    h.call_async("move_dropped", move |host| {
        host.sessions.retain(|s| s.key != key);
        // A save that was on its way would bring it back.
        store::delete(&key);
    })
    .await
    .ok_or_else(closing)?;
    ended(place, m).await;
    Ok(Some(plan.dir).filter(|d| d.is_dir()))
}

/// An arrival that did not end is as if it never was. Its package stays, to be received again.
async fn forget(place: &Place, m: Move, plan: Plan) -> Result<(), Refused> {
    let (p, id) = (place.clone(), m.id.clone());
    let rows = db("moves", |db| db.moves()).await?;
    work(move || take_back(&p, &m, &plan, &rows)).await.map_err(Refused::Failed)?;
    db("a move is forgotten", move |db| db.move_forget(&id)).await?;
    Ok(())
}

/// Takes the file of the engine back, unless another move put the one that is there: some engines have one place for a conversation.
fn forgotten(m: &Move, plan: &Plan, rows: &[Move]) {
    let Some(f) = &plan.engine else { return };
    let holds = |o: &Move| o.side == IN && o.id != m.id && matches!(o.state.as_str(), ARRIVING | WAITING | OPEN);
    let theirs = |o: &Move| super::body::<Plan>(o).is_ok_and(|p| p.engine.is_some_and(|e| e.file == f.file));
    if !rows.iter().any(|o| holds(o) && theirs(o)) {
        engine::take_back(&f.file, &f.sha256, &m.id);
    }
}

fn take_back(place: &Place, m: &Move, plan: &Plan, rows: &[Move]) -> Result<(), String> {
    place.clear(&m.id, &[place.inbox(&m.id)]);
    forgotten(m, plan, rows);
    uploads::remove_session(&place.data, &m.session_key);
    if !ours(place, &plan.dir, &m.id) {
        return Err("the working copy is not where Moe puts them".into());
    }
    if !plan.project.is_dir() {
        return if plan.dir.is_dir() { std::fs::remove_dir_all(&plan.dir).map_err(|e| e.to_string()) } else { Ok(()) };
    }
    code::take_away(&plan.project, &plan.dir, plan.branch.as_deref(), &m.id, &plan.code)
}

/// Whether `dir` is the folder Moe gives move `id`, which is the only one it deletes.
fn ours(place: &Place, dir: &Path, id: &str) -> bool {
    dir.file_name().is_some_and(|n| n.to_string_lossy() == format!("move-{id}")) && place.data.join("worktrees").canonicalize().is_ok_and(|root| dir.starts_with(root))
}

/// Deletes what an arrival that came to its end has no use for. True when nothing is left.
pub(super) fn tidy(place: &Place, m: &Move, rows: &[Move]) -> bool {
    let Ok(plan) = super::body::<Plan>(m) else { return false };
    let _one = super::TIDY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    match m.state.as_str() {
        WAITING => {
            place.clear(&m.id, &[]);
            false
        }
        OPEN => place.clear(&m.id, &[]) && (!plan.project.is_dir() || code::drop_ref(&plan.project, &m.id).is_ok()),
        UNDONE => {
            let files = place.clear(&m.id, &[]);
            forgotten(m, &plan, rows);
            uploads::remove_session(&place.data, &m.session_key);
            // One that somebody changed stays, with its branch.
            let gone = if plan.dir.is_dir() && !code::untouched(&plan.dir, &plan.code) {
                code::drop_ref(&plan.project, &m.id).is_ok()
            } else {
                ours(place, &plan.dir, &m.id) && code::take_away(&plan.project, &plan.dir, plan.branch.as_deref(), &m.id, &plan.code).is_ok()
            };
            files && gone
        }
        _ => false,
    }
}

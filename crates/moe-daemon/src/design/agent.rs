//! An agent draws in a design of its project (ADR 0230): `design_run`, `design_picture` and `design_save`, each on the thread of its call.
//!
//! What the agent writes is a file's name and commands. The name is looked at here and the commands in [`commands`]; what is let in goes as
//! data to a page of the agent's own, joined to the file the person has open.

use std::fs;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use moe_core::agent_page::UNTRUSTED;
use moe_core::contract::Contract;
use moe_proto::{ProtoError, Reason};
use serde_json::{Value, json};

use super::{EXTENSION, commands, failed, hex, inside, missing, read_bounded};
use crate::remote::Remote;
use crate::secret::sha256_hex;
use crate::views::{Drawing, Holder, Views};

pub const TOOLS: [&str; 3] = ["design_run", "design_picture", "design_save"];

/// A design with nothing in it, as the pinned editor saves one.
const BLANK: &[u8] = include_bytes!("blank.figcraft");
const MOST_ASKED: usize = 1 << 20;
const MOST_COMMANDS: usize = 200;
const MOST_TOLD: usize = 200_000;
const SCALES: std::ops::RangeInclusive<f64> = 0.1..=4.0;
/// A picture is the agent's to read and delete; one it forgot goes at a later call.
const KEEP: Duration = Duration::from_secs(3600);

/// How often its arrow moves while it draws: each time is two questions to the page.
const POINTS: Duration = Duration::from_millis(400);

/// Who calls, as the Host knows it: nothing here is what the agent says.
#[derive(Clone, Debug)]
pub struct Caller {
    /// Its session's.
    pub key: String,
    /// What the others in the file see, and what its comments are signed with.
    pub name: String,
    /// The project it works for, and the folder it works in: another one, when its card has a worktree.
    pub project: PathBuf,
    pub cwd: PathBuf,
    /// `None`: as the person's own.
    pub contract: Option<Contract>,
}

/// A design the caller may reach.
struct Place {
    folder: PathBuf,
    /// From `folder`.
    rel: String,
    /// With links followed. Of a file that is not there, where it would be.
    path: PathBuf,
    there: bool,
}

fn place(remote: &Remote, by: &Caller, named: &str) -> Result<Place, String> {
    let roots = (remote.roots())();
    let root = roots.into_iter().filter(|r| by.project.starts_with(r)).max_by_key(|r| r.as_os_str().len()).ok_or("your folder is not in a project of this Moe")?;
    // One that works for a card has a copy of the project, and that is all of it.
    let folder = if by.project == by.cwd { root } else { by.cwd.clone() };
    let no = || format!("not a .figcraft file of your project ({}): give its path there, with no \"..\"", folder.display());
    let rel: PathBuf = by.cwd.join(named).strip_prefix(&folder).map_err(|_| no())?.components().filter(|c| !matches!(c, Component::CurDir)).collect();
    if !rel.components().all(|c| matches!(c, Component::Normal(_))) || rel.extension().is_none_or(|e| e != EXTENSION) {
        return Err(no());
    }
    let rel = rel.to_str().ok_or_else(no)?.to_owned();
    if let Ok(path) = inside(&folder, &rel) {
        return Ok(Place { folder, rel, path, there: true });
    }
    // Something else is there, or a link to somewhere else.
    let full = folder.join(&rel);
    if full.symlink_metadata().is_ok() {
        return Err(no());
    }
    let real = |p: &Path| p.canonicalize().map_err(|_| format!("there is no {rel}, nor its folder"));
    let (parent, root) = (real(full.parent().unwrap_or(&folder))?, real(&folder)?);
    if !parent.starts_with(&root) {
        return Err(no());
    }
    let path = parent.join(full.file_name().ok_or_else(no)?);
    Ok(Place { folder, rel, path, there: false })
}

/// Whether the caller's contract lets it change the file, in the contract's own words.
fn may_change(by: &Caller, at: &Place) -> Result<(), String> {
    let Some(contract) = &by.contract else { return Ok(()) };
    let cwd = by.cwd.canonicalize().map_err(|e| e.to_string())?;
    contract.may_change(at.path.strip_prefix(&cwd).ok(), &at.rel)?;
    contract.may_call(&cwd.display().to_string(), "Edit", at.path.to_str())
}

fn told(e: ProtoError) -> String {
    match e.reason {
        Some(Reason::EditorMissing) => "FigCraft's editor is not downloaded on this computer, so nothing was done. The person downloads it once, in Moe, in the project's list of design files: ask them to".into(),
        Some(Reason::AppNewer) => "the FigCraft installed on this computer is newer than Moe's editor, and its file would lose what the editor does not know: nothing was saved. The person can save a copy from the design's View".into(),
        Some(Reason::DesignChanged) => "the file changed on the disk since this design was opened: nothing was saved. design_run with reload: true takes the file as it is now, and what was drawn and not saved is lost".into(),
        _ => e.message,
    }
}

/// Whether there is what draws a page, before anything is done for one.
fn can_draw(remote: &Remote, views: &Views) -> Result<(), String> {
    if !remote.designs().installed() {
        return Err(told(missing()));
    }
    if !views.ready() {
        return Err("Moe's browser engine, which draws the page, is not on this computer or is turned off, so nothing was done. The person downloads it once or turns it on, in Moe's Views: ask them to".into());
    }
    Ok(())
}

/// The caller's page of the design, in the file and live. And when its copy is not the one it was in, or is not the one the others are in,
/// what to say of it: nothing is drawn or saved then.
fn page(remote: &Arc<Remote>, views: &Views, by: &Caller, at: &Place) -> Result<(Drawing, Option<String>), String> {
    can_draw(remote, views)?;
    let designs = remote.designs();
    let door = || {
        // Two in different copies of one file would not see each other, and the last to save would win.
        let older = designs.known(&at.path).filter(|k| read_bounded(&at.path).is_ok_and(|bytes| sha256_hex(&bytes) != k.sha));
        match older.and_then(|k| views.holder(&by.key, &k.id)) {
            Some(Holder::Person) => return Err(format!("{} changed on the disk, and the person has it open in Moe as it was before: none of your commands was done. Ask them to close its View (what they did not save is lost), then call again", at.rel)),
            // What that one drew and did not save is its own to let go.
            Some(Holder::Agent(name)) => return Err(format!("{} changed on the disk, and another agent, {name}, still draws in it as it was before: none of your commands was done. Ask {name} to call design_run with reload: true (what it did not save is lost), then call again. With no call from it, its page closes by itself in ten minutes", at.rel)),
            None => {}
        }
        designs.address(remote, &at.folder, &at.rel, Some(&by.name)).map_err(told)
    };
    let drawing = views.draw(&by.key, &by.name, &at.path, &door)?;
    let Err(why) = drawing.ask("settled", &Value::Null) else {
        let said = other_copy(remote, at, &drawing, drawing.moved);
        return Ok((drawing, said));
    };
    let moved = drawing.moved;
    // Its ticket was good once: a page that lost the file does not find the way back.
    tracing::info!(%why, design = at.rel, "an agent's page is opened again");
    drop(drawing);
    views.put_away(&by.key, &at.path);
    let drawing = views.draw(&by.key, &by.name, &at.path, &door)?;
    drawing.ask("settled", &Value::Null)?;
    let said = other_copy(remote, at, &drawing, moved || drawing.moved);
    Ok((drawing, said))
}

fn other_copy(remote: &Remote, at: &Place, drawing: &Drawing, moved: bool) -> Option<String> {
    // Somebody else may have taken the newer file in, and then the disk is as it was last read.
    if remote.designs().known(&at.path).is_some_and(|k| k.id != drawing.copy) {
        return Some(format!("{} changed on the disk and was opened again in Moe: your page is still in the design as it was before, which the person does not see and cannot be saved. design_run with reload: true takes the file as it is now, and what you drew and did not save is lost", at.rel));
    }
    moved.then(|| format!("{} changed on the disk since your last call, and your page is now in the file as it is: what you drew before and did not save is not in it. Read the layers, then go on", at.rel))
}

/// One of [`TOOLS`].
pub fn tool(remote: &Arc<Remote>, by: &Caller, tool: &str, args: &Value) -> Result<String, String> {
    if args.to_string().len() > MOST_ASKED {
        return Err(format!("too much in one call (at most {MOST_ASKED} bytes): nothing was done. Give fewer commands at a time"));
    }
    let at = place(remote, by, args["path"].as_str().ok_or("path is required")?)?;
    let views = remote.views().ok_or("Moe has no Views here")?;
    match tool {
        "design_run" => run(remote, &views, by, &at, args),
        "design_picture" => picture(remote, &views, by, &at, args),
        "design_save" => save(remote, &views, by, &at),
        _ => Err(format!("unknown tool {tool}")),
    }
}

fn there(at: &Place) -> Result<(), String> {
    if at.there { Ok(()) } else { Err(format!("there is no {}: design_run with create: true makes it", at.rel)) }
}

fn run(remote: &Arc<Remote>, views: &Views, by: &Caller, at: &Place, args: &Value) -> Result<String, String> {
    let none = Vec::new();
    let steps = match &args["commands"] {
        Value::Null => &none,
        given => given.as_array().ok_or("commands is a list of {command, params}")?,
    };
    if steps.len() > MOST_COMMANDS {
        return Err(format!("at most {MOST_COMMANDS} commands in a call: nothing was done"));
    }
    // All are looked at before any is done.
    let mut asked = Vec::with_capacity(steps.len());
    let mut changes = false;
    for step in steps {
        let name = step["command"].as_str().ok_or("each of commands is {command, params}")?;
        changes |= commands::check(name, &step["params"])?;
        asked.push((name, &step["params"]));
    }
    let (create, reload) = (args["create"] == true && !at.there, args["reload"] == true);
    // To reload changes no file: who may only read has to get to the newer one too.
    if changes || create {
        may_change(by, at)?;
    }
    can_draw(remote, views)?;
    if create {
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&at.path).map_err(|e| format!("{} was not made: {e}", at.rel))?;
        file.write_all(BLANK).map_err(|e| e.to_string())?;
    } else {
        there(at)?;
    }
    if reload {
        views.let_go(&by.key, &at.path);
    }
    let (page, other) = page(remote, views, by, at).map_err(|why| if create { format!("{why}\n{} was made, with nothing in it", at.rel) } else { why })?;
    if changes && let Some(other) = &other {
        return Err(format!("none of your commands was done: {other}"));
    }
    if changes || create {
        show(remote, views, by, at);
    }
    let mut done: Vec<Value> = Vec::new();
    let mut failed = None;
    let (mut pointed, mut ahead) = (None::<Instant>, None);
    for (name, params) in asked {
        match one(&page, &by.name, name, params) {
            Ok(result) => {
                ahead = layer_of(&result).or_else(|| layer_of(params)).filter(|_| changes).or(ahead);
                if pointed.is_none_or(|at| at.elapsed() >= POINTS)
                    && let Some(layer) = ahead.take()
                {
                    point(&page, layer);
                    pointed = Some(Instant::now());
                }
                done.push(json!({ "command": name, "result": result }));
            }
            Err(why) => {
                failed = Some(format!("{name}: {why}"));
                break;
            }
        }
    }
    if let Some(layer) = ahead {
        point(&page, layer);
    }
    let lost = changes.then(|| page.ask("settled", &Value::Null).err()).flatten();
    let all = json!(done).to_string();
    let said = if all.len() > MOST_TOLD {
        // What was done stays done: only the answer is too long.
        format!("the answers are {} bytes, too many to give (at most {MOST_TOLD}). Ask for less: depth, fields or outline in document.inspect and node.get, query in help", all.len())
    } else {
        all
    };
    if let Some(why) = lost {
        // Past its size the server takes nothing more, and says so in these words.
        let large = ["large", "limit"].iter().any(|w| why.contains(w));
        let split = if large { ". It is too large to draw in: put part of it in another file" } else { "" };
        return Err(format!("{UNTRUSTED}\nFigCraft did not keep all of this: {why}{split}\nRead the layers before you go on. What the commands answered: {said}"));
    }
    if let Some(why) = failed {
        return Err(format!("{UNTRUSTED}\nstopped at command {} of {}: {why}\nthe ones before it are done: {said}", done.len() + 1, steps.len()));
    }
    // The file may have been taken in again while this was done.
    let other = other.or_else(|| other_copy(remote, at, &page, false));
    if let Some(other) = other {
        return Ok(format!("{UNTRUSTED}\n{said}\n{other}"));
    }
    let drawn = if changes { "\nDrawn, and whoever has the design open sees it. It is not in the project's file until design_save." } else { "" };
    Ok(format!("{UNTRUSTED}\n{said}{drawn}"))
}

/// The person sees what is drawn in a design of the project while it is drawn, with nothing to open. One they closed stays closed.
fn show(remote: &Arc<Remote>, views: &Views, by: &Caller, at: &Place) {
    // The file of a card's worktree is not the project's yet, and has no View.
    if by.project != by.cwd {
        return;
    }
    let (project, news) = (at.folder.display().to_string(), views.is_news(&by.key, &at.path));
    let there = || views.list().iter().any(|v| v.project.as_ref() == Some(&project) && v.design.as_ref() == Some(&at.rel));
    if !news && !there() {
        return;
    }
    match super::as_view(remote, &project, at.folder.clone(), &at.rel) {
        Ok(no) => views.drawn_by(no, &by.key),
        // The agent draws all the same.
        Err(e) => tracing::info!(why = e.message, design = at.rel, "nobody is shown what is drawn"),
    }
}

/// The layer that a command says it made or was given: the last, when there are several.
fn layer_of(said: &Value) -> Option<u64> {
    let last = |key: &str| said[key].as_array()?.last().cloned();
    said["id"].as_u64().or_else(|| last("ids")?.as_u64()).or_else(|| layer_of(&last("results")?))
}

/// The others in the file see whose hand it is, as they see a person's: its arrow, with its name, goes to the layer. What it selected is not
/// touched, as its next command may be about that.
fn point(page: &Drawing, layer: u64) {
    let run = |command: &str, params: Value| page.ask("engine.execute", &json!({ "command": command, "params": params }));
    let Ok(at) = run("node.get", json!({ "id": layer, "fields": ["absoluteBounds"] })) else { return };
    let of = |key: &str| at["absoluteBounds"][key].as_f64();
    if let (Some(x), Some(y), Some(w), Some(h)) = (of("x"), of("y"), of("width"), of("height")) {
        let _ = run("collab.cursor", json!({ "x": x + w / 2.0, "y": y + h / 2.0 }));
    }
}

fn one(page: &Drawing, name: &str, command: &str, params: &Value) -> Result<Value, String> {
    let params = if params.is_null() { json!({}) } else { params.clone() };
    match command {
        "help" => {
            let query = params["query"].as_str().unwrap_or_default().to_lowercase();
            let all = page.ask("commands", &Value::Null)?;
            let mine = all.as_array().into_iter().flatten().filter(|c| c["id"].as_str().is_some_and(commands::is_let_in));
            let named = |c: &&Value| query.is_empty() || ["id", "label", "params"].iter().any(|k| c[*k].as_str().is_some_and(|t| t.to_lowercase().contains(&query)));
            // With nothing asked, the names: what each takes is a quarter of a million letters.
            Ok(mine.filter(named).map(|c| if query.is_empty() { c["id"].clone() } else { json!({ "command": c["id"], "does": c["label"], "params": c["params"] }) }).collect())
        }
        "document.inspect" => page.ask("document.inspect", &params),
        _ => page.ask("engine.execute", &json!({ "command": command, "params": params, "agent": name })),
    }
}

fn picture(remote: &Arc<Remote>, views: &Views, by: &Caller, at: &Place, args: &Value) -> Result<String, String> {
    there(at)?;
    let scale = args["scale"].as_f64().unwrap_or(1.0);
    if !SCALES.contains(&scale) {
        return Err("scale is from 0.1 to 4".into());
    }
    let ids = match &args["ids"] {
        Value::Null => None,
        given => Some(given.as_array().filter(|a| !a.is_empty() && a.iter().all(Value::is_u64)).ok_or("ids is a list of layers, by their numbers")?),
    };
    let (page, other) = page(remote, views, by, at)?;
    let params = match ids {
        Some(ids) => json!({ "scale": scale, "ids": ids }),
        None => {
            // With none named it would be what the agent selected last.
            page.ask("engine.execute", &json!({ "command": "select.none", "params": {} }))?;
            json!({ "scale": scale })
        }
    };
    let drawn = page.ask("ui.render", &params)?;
    let png = drawn["data"].as_str().and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok()).filter(|b| b.starts_with(b"\x89PNG")).ok_or("there is nothing to draw: the page has no layer")?;
    let dir = std::env::temp_dir().join("moe-designs");
    super::private_dir(&dir).map_err(|e| e.to_string())?;
    moe_host::snapshot_ui::sweep(&dir, KEEP);
    let mut raw = [0; 8];
    getrandom::fill(&mut raw).map_err(|e| e.to_string())?;
    let to = dir.join(format!("{}.png", hex(&raw)));
    fs::write(&to, &png).map_err(|e| e.to_string())?;
    Ok(json!({ "path": to.display().to_string(), "bytes": png.len(), "note": format!("In a temporary folder: look at it, then delete it.{}", other.map(|o| format!(" {o}")).unwrap_or_default()) }).to_string())
}

fn save(remote: &Arc<Remote>, views: &Views, by: &Caller, at: &Place) -> Result<String, String> {
    there(at)?;
    may_change(by, at)?;
    let (page, other) = page(remote, views, by, at)?;
    if let Some(other) = other {
        return Err(format!("nothing was saved: {other}"));
    }
    let edited = || {
        let file = page.ask("engine.execute", &json!({ "command": "file.saveAs", "params": { "data": true } })).map_err(failed)?;
        let bytes = file["data"].as_str().and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok()).ok_or_else(|| failed("the editor did not give the file"))?;
        Ok((bytes, page.copy.clone()))
    };
    let written = remote.designs().save(&at.folder, &at.rel, false, edited).map_err(told)?;
    tracing::info!(design = written, "an agent saved a design");
    Ok(format!("saved: {written}"))
}

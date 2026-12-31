//! What Codegraph wrote, as Moe reads it: the names of a project, and who uses which.
//!
//! All of it is read at once, in less than a second for a project of 26 000 names, and is looked through in memory.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use moe_core::blast_radius::{Side, User};
use moe_proto::{CodeSymbol, SymbolKind, SymbolUse, SymbolUses};
use rusqlite::{Connection, OpenFlags};

use super::Tests;

/// The most symbols that are listed, and of each end of the uses of one.
const LIST_MAX: usize = 200;
/// Who uses one symbol, and what it uses: the page counts them by file and by part of the project, so all of them go.
const USES_MAX: usize = 2_000;
/// The longest words of a source that are sent.
const WORDS_MAX: usize = 600;

struct Node {
    id: String,
    /// With what it is of.
    name: String,
    kind: SymbolKind,
    path: String,
    line: u32,
    end: u32,
    signature: Option<String>,
    about: Option<String>,
}

#[derive(Clone, Copy)]
struct Use {
    other: u32,
    line: u32,
    maybe: bool,
}

#[derive(Default)]
pub struct Graph {
    nodes: Vec<Node>,
    by_id: HashMap<String, u32>,
    used_by: Vec<Vec<Use>>,
    uses: Vec<Vec<Use>>,
    /// Every line each is used on, where `used_by` has the first of each user: in which of `nodes`, the line, and whether it is only maybe.
    places: Vec<Vec<Use>>,
}

fn open(index: &Path) -> rusqlite::Result<Connection> {
    // Not read-only: a journal beside it could not be read then.
    let db = Connection::open_with_flags(index, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    db.busy_timeout(std::time::Duration::from_secs(5))?;
    db.pragma_update(None, "query_only", 1)?;
    Ok(db)
}

/// Whether Codegraph wrote all of it, once.
pub fn whole(index: &Path) -> bool {
    index.is_file() && open(index).and_then(|db| db.query_row("SELECT value FROM project_metadata WHERE key = 'index_state'", [], |r| r.get::<_, String>(0))).is_ok_and(|state| state == "complete")
}

/// What is shown of the kinds Codegraph has; the others count for what they are inside of.
fn kind(word: &str, name: &str) -> Option<SymbolKind> {
    Some(match word {
        "function" => SymbolKind::Function,
        "method" => SymbolKind::Method,
        "struct" => SymbolKind::Struct,
        "class" => SymbolKind::Class,
        "enum" => SymbolKind::Enum,
        "trait" => SymbolKind::Trait,
        "interface" => SymbolKind::Interface,
        "type_alias" => SymbolKind::Type,
        "constant" | "variable" if name != "_" => SymbolKind::Constant,
        "file" => SymbolKind::File,
        _ => return None,
    })
}

/// Whether Codegraph is sure of what a name is, by how it found it. Measured on Moe: by the name alone it takes a method of the standard
/// library for one of the project.
fn sure(by: Option<&str>, confidence: f64, through: bool) -> bool {
    match by {
        None | Some("import" | "qualified-name" | "function-ref") => true,
        Some("instance-method") => confidence >= 0.8,
        Some("exact-match") => confidence >= 0.9 && !through,
        Some(_) => false,
    }
}

/// `a/b` of `a/b/c/d.rs`: of two things with one name, the one from here is meant.
fn near(path: &str) -> &str {
    let end = path.match_indices('/').nth(1).map_or(0, |(n, _)| n);
    &path[..end]
}

pub fn last(name: &str) -> &str {
    name.rsplit("::").next().unwrap_or(name)
}

impl Graph {
    pub fn read(index: &Path) -> rusqlite::Result<Self> {
        let db = open(index)?;
        let mut graph = Graph::default();
        // Of each name Codegraph has: where it is in `nodes`, or `None` for one that counts for what it is inside of.
        let mut all: HashMap<String, Option<u32>> = HashMap::new();
        let mut files: HashMap<String, u32> = HashMap::new();
        let mut paths: Vec<(String, String)> = vec![];
        let mut rows = db.prepare("SELECT id, kind, name, qualified_name, file_path, start_line, end_line, signature, docstring FROM nodes")?;
        let mut rows = rows.query([])?;
        while let Some(r) = rows.next()? {
            let (id, path): (String, String) = (r.get(0)?, r.get(4)?);
            let Some(kind) = kind(r.get_ref(1)?.as_str()?, r.get_ref(2)?.as_str()?) else {
                all.insert(id.clone(), None);
                paths.push((id, path));
                continue;
            };
            let n = graph.nodes.len() as u32;
            let words = |t: Option<String>| t.map(|t| moe_core::text::cut_chars(&t, WORDS_MAX)).filter(|t| !t.is_empty());
            let name = if kind == SymbolKind::File { path.clone() } else { r.get(3)? };
            if kind == SymbolKind::File {
                files.insert(path.clone(), n);
            }
            graph.nodes.push(Node { id: id.clone(), name, kind, path, line: r.get(5)?, end: r.get(6)?, signature: words(r.get(7)?), about: words(r.get(8)?) });
            all.insert(id, Some(n));
        }
        let mut inside: HashMap<String, String> = HashMap::new();
        let mut rows = db.prepare("SELECT target, source FROM edges WHERE kind = 'contains'")?;
        let mut rows = rows.query([])?;
        while let Some(r) = rows.next()? {
            let id: String = r.get(0)?;
            if all.get(&id) == Some(&None) {
                inside.insert(id, r.get(1)?);
            }
        }
        // The name of one of an enum is not the name of the enum, though it counts for it.
        let members: HashSet<String> = paths.iter().map(|p| p.0.clone()).collect();
        for (id, path) in paths {
            let mut at = &id;
            // As deep as names go; no circle is followed for ever.
            for _ in 0..8 {
                let Some(of) = inside.get(at) else { break };
                at = of;
                if let Some(Some(n)) = all.get(at) {
                    let n = *n;
                    all.insert(id.clone(), Some(n));
                    break;
                }
            }
            if all[&id].is_none() && let Some(file) = files.get(&path) {
                all.insert(id, Some(*file));
            }
        }
        // Codegraph's own change with the line: an agent that writes above a symbol would close the page somebody has of it.
        let mut same: HashMap<String, u32> = HashMap::new();
        for node in &mut graph.nodes {
            node.id = format!("{}#{}", node.path, node.name);
            let nth = same.entry(node.id.clone()).or_default();
            *nth += 1;
            if *nth > 1 {
                node.id.push_str(&format!("~{nth}"));
            }
        }
        graph.by_id = graph.nodes.iter().zip(0..).map(|(n, at)| (n.id.clone(), at)).collect();

        // (who, whom): where, and whether only the name is the same.
        let mut uses: HashMap<(u32, u32), (u32, bool)> = HashMap::new();
        let mut brought: Vec<(u32, u32, u32)> = vec![];
        graph.places = vec![vec![]; graph.nodes.len()];
        let mut rows = db.prepare(
            "SELECT source, target, kind = 'imports', ifnull(line, 0), json_extract(metadata, '$.resolvedBy'), ifnull(json_extract(metadata, '$.confidence'), 0), \
             ifnull(instr(json_extract(metadata, '$.refName'), '.'), 0) FROM edges WHERE kind <> 'contains'",
        )?;
        let mut rows = rows.query([])?;
        while let Some(r) = rows.next()? {
            let at = |n: usize| -> rusqlite::Result<Option<u32>> { Ok(all.get(r.get_ref(n)?.as_str()?).copied().flatten()) };
            let (Some(who), Some(whom)) = (at(0)?, at(1)?) else { continue };
            let (line, imports): (u32, bool) = (r.get(3)?, r.get(2)?);
            let by: Option<String> = r.get(4)?;
            let maybe = !imports && !sure(by.as_deref(), r.get(5)?, r.get::<_, i64>(6)? > 0);
            let member = members.contains(r.get_ref(1)?.as_str()?);
            graph.places[whom as usize].push(Use { other: who, line, maybe: maybe || member });
            if imports {
                brought.push((who, whom, line));
            } else {
                graph.found(&mut uses, who, whom, line, maybe);
            }
        }
        // `self.go()` that was not found, though what it is of has a `go`: Codegraph does not look there when the name is common.
        let mut by_name: HashMap<&str, Vec<u32>> = HashMap::new();
        for (n, at) in graph.nodes.iter().zip(0..) {
            by_name.entry(&n.name).or_default().push(at);
        }
        let mut rows = db.prepare("SELECT from_node_id, reference_name, line FROM unresolved_refs WHERE status = 'failed' AND (reference_name LIKE 'self.%' OR reference_name LIKE 'this.%')")?;
        let mut rows = rows.query([])?;
        while let Some(r) = rows.next()? {
            let (Some(who), (_, name)) = (all.get(r.get_ref(0)?.as_str()?).copied().flatten(), r.get_ref(1)?.as_str()?.split_once('.').unwrap_or_default()) else { continue };
            let Some((of, _)) = graph.nodes[who as usize].name.rsplit_once("::") else { continue };
            let Some(same) = by_name.get(format!("{of}::{name}").as_str()) else { continue };
            let here = near(&graph.nodes[who as usize].path);
            let from_here = |n: &&u32| same.len() == 1 || near(&graph.nodes[**n as usize].path) == here;
            for whom in same.iter().filter(from_here) {
                graph.places[*whom as usize].push(Use { other: who, line: r.get(2)?, maybe: false });
                graph.found(&mut uses, who, *whom, r.get(2)?, false);
            }
        }
        // A file that brings a name in uses it, even where Codegraph does not see how: in a macro.
        let seen: HashSet<(&str, u32)> = uses.keys().map(|(who, whom)| (graph.nodes[*who as usize].path.as_str(), *whom)).collect();
        let brought: Vec<_> = brought.into_iter().filter(|(who, whom, _)| !seen.contains(&(graph.nodes[*who as usize].path.as_str(), *whom))).collect();
        for (who, whom, line) in brought {
            graph.found(&mut uses, who, whom, line, false);
        }
        (graph.used_by, graph.uses) = (vec![vec![]; graph.nodes.len()], vec![vec![]; graph.nodes.len()]);
        for ((who, whom), (line, maybe)) in uses {
            graph.used_by[whom as usize].push(Use { other: who, line, maybe });
            graph.uses[who as usize].push(Use { other: whom, line, maybe });
        }
        Ok(graph)
    }

    /// One use of something. Of two, the one that is for sure stays, and then the first of the file.
    fn found(&self, uses: &mut HashMap<(u32, u32), (u32, bool)>, who: u32, whom: u32, line: u32, maybe: bool) {
        // A file is no symbol, and what calls itself changes with itself.
        if who == whom || self.nodes[whom as usize].kind == SymbolKind::File {
            return;
        }
        let had = uses.entry((who, whom)).or_insert((line, maybe));
        if (maybe, line) < (had.1, had.0) {
            *had = (line, maybe);
        }
    }

    fn symbol(&self, n: u32) -> CodeSymbol {
        let node = &self.nodes[n as usize];
        CodeSymbol { id: node.id.clone(), name: node.name.clone(), kind: node.kind, path: node.path.clone(), line: node.line, users: self.users(n) }
    }

    /// How many use it for sure.
    fn users(&self, n: u32) -> u32 {
        self.used_by[n as usize].iter().filter(|u| !u.maybe).count() as u32
    }

    /// The symbols with all of these words in their names or in their files, whether there are more, and how many of each kind have them.
    pub fn find(&self, query: &str, kind: Option<SymbolKind>) -> (Vec<CodeSymbol>, bool, Vec<(SymbolKind, u32)>) {
        let query = query.trim().to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let mut kinds: BTreeMap<SymbolKind, u32> = BTreeMap::new();
        let mut found: Vec<(u8, std::cmp::Reverse<u32>, &str, u32)> = vec![];
        for (node, n) in self.nodes.iter().zip(0..).filter(|(node, _)| node.kind != SymbolKind::File) {
            let name = node.name.to_lowercase();
            let far = |w: &&str| !name.contains(*w);
            // The file only for the words the name does not have: most are found, or not, by their names.
            if words.iter().any(far) && { let path = node.path.to_lowercase(); words.iter().filter(|w| far(w)).any(|w| !path.contains(*w)) } {
                continue;
            }
            *kinds.entry(node.kind).or_default() += 1;
            if kind.is_some_and(|k| k != node.kind) {
                continue;
            }
            let own = last(&name);
            let rank = match own {
                _ if words.is_empty() => 0,
                _ if own == query || name == query => 0,
                _ if own.starts_with(&query) => 1,
                _ if own.contains(&query) => 2,
                _ if !words.iter().any(far) => 3,
                _ => 4,
            };
            found.push((rank, std::cmp::Reverse(self.users(n)), &node.name, n));
        }
        found.sort_unstable();
        let more = found.len() > LIST_MAX;
        found.truncate(LIST_MAX);
        (found.into_iter().map(|(.., n)| self.symbol(n)).collect(), more, kinds.into_iter().collect())
    }

    pub fn uses_of(&self, id: &str, tests: &Tests) -> Option<SymbolUses> {
        let n = *self.by_id.get(id)?;
        let node = self.nodes.get(n as usize).filter(|node| node.kind != SymbolKind::File)?;
        let side = |all: &[Use], theirs: bool| {
            let mut all: Vec<_> = all.iter().map(|u| {
                let symbol = self.symbol(u.other);
                // The line is of who uses.
                let test = tests.has(&symbol.path, if theirs { u.line } else { symbol.line });
                SymbolUse { symbol, line: u.line, maybe: u.maybe, test }
            }).collect();
            all.sort_by(|a, b| (a.maybe, a.test, &a.symbol.path, a.line).cmp(&(b.maybe, b.test, &b.symbol.path, b.line)));
            all
        };
        let (mut used_by, mut uses) = (side(&self.used_by[n as usize], true), side(&self.uses[n as usize], false));
        let more = used_by.len() > USES_MAX || uses.len() > USES_MAX;
        used_by.truncate(USES_MAX);
        uses.truncate(USES_MAX);
        Some(SymbolUses { symbol: self.symbol(n), signature: node.signature.clone(), about: node.about.clone(), used_by, uses, more })
    }

    /// Where the text of one ends, and every line it is used on, by file: for sure or maybe.
    pub fn places_of(&self, id: &str) -> Option<(u32, Vec<(&str, u32, bool)>)> {
        let n = *self.by_id.get(id)? as usize;
        let at = |u: &Use| (self.nodes[u.other as usize].path.as_str(), u.line, u.maybe);
        let mut all: Vec<_> = self.places[n].iter().filter(|u| u.line > 0).map(at).collect();
        all.sort_unstable();
        // Of two on one line, the one that is for sure.
        all.dedup_by_key(|p| (p.0, p.1));
        Some((self.nodes[n].end, all))
    }

    /// The symbols of a file.
    fn of_file<'a>(&'a self, path: &'a str) -> impl Iterator<Item = u32> + 'a {
        self.nodes.iter().zip(0..).filter(move |(n, _)| n.path == path && n.kind != SymbolKind::File).map(|(_, n)| n)
    }

    /// The ones of a file with these names.
    pub fn named(&self, path: &str, names: &[String]) -> Vec<u32> {
        self.of_file(path).filter(|n| names.iter().any(|name| name == last(&self.nodes[*n as usize].name))).collect()
    }

    /// The ones of a file that a change is in.
    pub fn changed(&self, path: &str, side: &Side) -> Vec<u32> {
        let all: Vec<u32> = self.of_file(path).collect();
        let spans: Vec<_> = all.iter().map(|n| (self.nodes[*n as usize].line, self.nodes[*n as usize].end)).collect();
        side.innermost(&spans).into_iter().map(|at| all[at]).collect()
    }

    /// Its id, its name and who uses it, but for the ones that change `too`.
    pub fn users_of(&self, n: u32, too: &[u32], tests: &Tests) -> (String, String, Vec<User>) {
        let mut users: Vec<User> = self.used_by[n as usize]
            .iter()
            .filter(|u| !too.contains(&u.other))
            .map(|u| {
                let node = &self.nodes[u.other as usize];
                User { name: node.name.clone(), path: node.path.clone(), line: u.line, maybe: u.maybe, test: tests.has(&node.path, u.line) }
            })
            .collect();
        users.sort_by(|a, b| (a.maybe, a.test, &a.path, a.line).cmp(&(b.maybe, b.test, &b.path, b.line)));
        let node = &self.nodes[n as usize];
        (node.id.clone(), node.name.clone(), users)
    }
}

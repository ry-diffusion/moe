//! Finds a file of the project edited by hand in the shell (MOE-1467): `sed -i`, `perl -pi`, `cat > file <<EOF`, `echo … > file`, `tee`
//! and a `python` or `node` script that writes. The person follows an agent by its diffs, and these leave none; Claude has Edit and
//! Write for them. The same change over many files is not by hand, since Edit has no batch: one command or one list with [`MANY`] files
//! or more, and a glob, a loop or `xargs`, which name no file that exists. It reads the text, it is not a sandbox: a script kept in
//! another file is not opened.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use super::shell::{Run, balanced, basename, runs};

/// A file from this size on is not read whole as a text.
const BIG: u64 = 8 << 20;
/// From this many files on, a change is a batch.
const MANY: usize = 4;

/// What a line edits by hand.
#[derive(Debug, PartialEq, Eq)]
pub struct ByHand {
    /// The files, from the project's root.
    pub files: Vec<String>,
    /// The only file does not exist yet.
    pub new: bool,
}

/// The files of the project at `root` that `line`, run in `cwd`, edits by hand.
pub fn find(line: &str, cwd: &Path, root: &Path) -> Option<ByHand> {
    let (line, bodies) = heredocs(line);
    let mut place = Place { root, dir: cwd.to_path_buf() };
    let mut files = BTreeSet::new();
    let mut before = "";
    let runs = runs(&line);
    // The ones of `(…)` and `$(…)` come first: the line itself starts again from where it runs.
    let mut inner = runs.first().is_some_and(|r| r.sub);
    for r in &runs {
        if inner && !r.sub {
            (inner, place.dir) = (false, cwd.to_path_buf());
        }
        let args = &r.words[1..];
        let typed: &[String] = match program(r) {
            "cd" => {
                place.enter(args.first().map_or("~", String::as_str));
                &[]
            }
            "sed" | "gsed" | "perl" if args.iter().any(|a| in_place(a)) => {
                let named: BTreeSet<String> = args.iter().filter_map(|a| place.file(a)).collect();
                files.extend(named.iter().filter(|_| named.len() < MANY).cloned());
                &[]
            }
            "tee" if !bodies.is_empty() || matches!(before, "echo" | "printf") => args,
            "echo" | "printf" => &r.into,
            // `cat a > b` copies; `cat > b <<EOF` writes what was typed.
            "cat" if args.is_empty() && !bodies.is_empty() => &r.into,
            _ => &[],
        };
        files.extend(typed.iter().filter(|a| !a.starts_with('-')).filter_map(|a| place.inside(a)));
        if is_interpreter(program(r)) {
            let inline = args.windows(2).filter(|w| w[0].starts_with('-') && w[0].ends_with(['c', 'e'])).map(|w| &w[1]);
            files.extend(inline.chain(&bodies).flat_map(|code| written(code, &place)));
        }
        before = program(r);
    }
    let new = files.len() == 1 && files.iter().all(|f| !root.join(f).exists());
    (!files.is_empty()).then(|| ByHand { new, files: files.into_iter().collect() })
}

/// What the agent reads instead of running the line.
pub fn refusal(e: &ByHand) -> String {
    let tool = if e.new { "Write" } else { "Edit (the old text, the new text)" };
    format!(
        "DO NOT EDIT FILES THROUGH THE SHELL ({}). Use {tool}: the person follows each change as a diff. For several changes, send several Edit calls in one message. The shell is only for the same change over many files.",
        e.files.join(", ")
    )
}

/// Whether `line` does nothing but show or search files. Not so when it counts, sorts or cuts, follows a file that grows, reads what another
/// program says, or reads a [`BIG`] one.
pub fn only_reads(line: &str, cwd: &Path) -> bool {
    let runs = runs(line);
    let home = || PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let big = |f: &str| std::fs::metadata(f.strip_prefix("~/").map_or_else(|| cwd.join(f), |f| home().join(f))).is_ok_and(|m| m.is_file() && m.len() > BIG);
    let mut named = false;
    for r in &runs {
        let args = &r.words[1..];
        // A number is the value of a flag; the first word of a search is what it looks for.
        let words = args.iter().filter(|a| !a.starts_with('-') && !a.bytes().all(|b| b.is_ascii_digit()));
        let files: Vec<&String> = match program(r) {
            "cat" | "head" | "nl" => words.collect(),
            "tail" if !args.iter().any(|a| matches!(a.as_str(), "-f" | "-F" | "--follow")) => words.collect(),
            "grep" | "egrep" | "fgrep" | "rg" => words.skip(1).collect(),
            "sed" if !args.iter().any(|a| in_place(a)) => words.skip(1).collect(),
            "cd" | "echo" | "ls" | "pwd" | "true" => vec![],
            _ => return false,
        };
        if !r.into.is_empty() || files.iter().any(|f| big(f)) {
            return false;
        }
        named |= !files.is_empty();
    }
    named
}

fn program(r: &Run) -> &str {
    basename(&r.words[0])
}

fn is_interpreter(p: &str) -> bool {
    p.starts_with("python") || matches!(p, "node" | "bun" | "deno" | "ruby" | "perl" | "uv")
}

/// `-i`, `-i.bak`, `-Ei`, `-0pi`, `--in-place`. Perl's `-MList::Util` and `-Ilib` take a value, not flags.
fn in_place(a: &str) -> bool {
    a.starts_with("--in-place") || a.strip_prefix('-').is_some_and(|f| !f.starts_with(['-', 'M', 'm', 'I']) && f.chars().take_while(char::is_ascii_alphanumeric).any(|c| c == 'i'))
}

/// The files a script writes to, as far as its text says. None of one that walks folders or a list of [`MANY`] files: it is a batch.
fn written(code: &str, place: &Place) -> Vec<String> {
    let all = literals(code);
    // `K = 'src/view/'`, then `edit(K + 'a.rs')`.
    let folders: Vec<&String> = all.iter().filter(|l| l.ends_with('/')).collect();
    let files = |names: &[String]| -> BTreeSet<String> {
        let names = names.iter().filter(|n| !n.contains(char::is_whitespace));
        names.flat_map(|n| place.file(n).or_else(|| folders.iter().find_map(|f| place.file(&format!("{f}{n}"))))).collect()
    };
    let mut lists = [" in [", " in (", "= [", "=["].iter().flat_map(|w| code.split(w).skip(1)).map(|l| literals(l.split([']', ')']).next().unwrap_or_default()));
    if ["glob(", "os.walk", "ls-files", "readdir"].iter().any(|w| code.contains(w)) || lists.any(|l| files(&l).len() >= MANY) {
        return Vec::new();
    }
    let mut out = BTreeSet::new();
    for target in targets(code) {
        let mut names = literals(&target);
        if names.is_empty() {
            // `p = 'a.rs'`, then `open(p, 'w')`.
            let set = code.split(['\n', ';']).filter_map(|s| s.split_once('=')).filter(|(name, _)| name.split_whitespace().last() == Some(target.trim()));
            names = set.flat_map(|(_, value)| literals(value)).collect();
        }
        // A parameter or the variable of a loop: any name in the script may be the one.
        out.extend(files(if names.is_empty() { &all } else { &names }));
    }
    out.into_iter().collect()
}

/// What stands for the file in each write of a script: `open(HERE, 'w')`, `HERE.write_text(`, `writeFileSync(HERE,`.
fn targets(code: &str) -> Vec<String> {
    let args = |rest: &str| balanced(&rest.chars().collect::<Vec<_>>(), 0).0;
    let opened = code.split("open(").skip(1).filter_map(|rest| {
        let args = args(rest);
        let mode = |s: &str| ["w", "a", "x", "r+"].iter().any(|m| s.trim_start().trim_start_matches("mode=").strip_prefix(['\'', '"']).is_some_and(|s| s.starts_with(m)));
        let comma = args.match_indices(',').find(|(i, _)| mode(&args[i + 1..]))?.0;
        Some(args[..comma].to_string())
    });
    let pathlib = [".write_text(", ".write_bytes("].into_iter().flat_map(|w| {
        let pieces: Vec<&str> = code.split(w).collect();
        pieces[..pieces.len() - 1].iter().map(|p| p.rsplit(['\n', ';']).next().unwrap_or(p).rsplit(": ").next().unwrap_or(p).to_string()).collect::<Vec<_>>()
    });
    let node = ["writeFile(", "writeFileSync(", "appendFileSync(", "File.write("].into_iter().flat_map(|w| code.split(w).skip(1)).map(|rest| args(rest).split(',').next().unwrap_or_default().to_string());
    opened.chain(pathlib).chain(node).collect()
}

/// The texts between quotes, line by line.
fn literals(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    for mut rest in code.lines() {
        while let Some(i) = rest.find(['\'', '"', '`']) {
            let (quote, inner) = rest[i..].split_at(1);
            let Some((text, after)) = inner.split_once(quote) else { break };
            out.push(text.to_string());
            rest = after;
        }
    }
    out
}

/// Takes the here-documents out of `line`: what is left still says `<<` where each was, and the bodies come apart.
fn heredocs(line: &str) -> (String, Vec<String>) {
    let (mut left, mut bodies) = (String::new(), Vec::new());
    let mut lines = line.lines();
    while let Some(l) = lines.next() {
        left.push_str(l);
        left.push('\n');
        let l = l.replace("<<<", "");
        for word in l.split("<<").skip(1) {
            let word = word.trim_start_matches('-').trim_start().trim_start_matches(['\'', '"', '\\']);
            let end = &word[..word.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(word.len())];
            if !end.is_empty() && !end.starts_with(|c: char| c.is_ascii_digit()) {
                bodies.push(lines.by_ref().take_while(|b| b.trim() != end).collect::<Vec<_>>().join("\n"));
            }
        }
    }
    (left, bodies)
}

/// Where the names of a line are looked for: the project, and the folder the line is in by then.
struct Place<'a> {
    root: &'a Path,
    dir: PathBuf,
}

impl Place<'_> {
    fn enter(&mut self, dir: &str) {
        self.dir = match dir.strip_prefix('~') {
            Some(rest) => PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(rest.trim_start_matches('/')),
            None => self.dir.join(dir),
        };
    }

    /// A file of the project that exists, from its root. `/src/a.rs` too: scripts write `ROOT + '/src/a.rs'`.
    fn file(&self, name: &str) -> Option<String> {
        let there = |f: &String| self.root.join(f).is_file();
        self.inside(name).filter(there).or_else(|| name.strip_prefix('/').map(str::to_string).filter(there))
    }

    /// `name` from the project's root. None outside it, in what no one writes by hand (`target`, `node_modules`, `.git`, `dist`), and
    /// when the shell has yet to fill it in.
    fn inside(&self, name: &str) -> Option<String> {
        let mut clean = PathBuf::new();
        for c in self.dir.join(name).components() {
            match c {
                Component::ParentDir => {
                    clean.pop();
                }
                Component::CurDir => {}
                c => clean.push(c),
            }
        }
        let rel = clean.strip_prefix(self.root).ok()?.to_str()?.replace('\\', "/");
        let made = rel.split('/').any(|c| matches!(c, "" | "target" | "node_modules" | ".git" | "dist"));
        (!made && !rel.contains(['$', '~', '`', '*'])).then_some(rel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> moe_tmp::TempPath {
        let root = moe_tmp::TempPath::new("moe-by-hand", "");
        for f in ["src/a.rs", "src/b.rs", "src/c.rs", "src/d.rs", "build.sh", "crates/x/Cargo.toml", "target/out.txt"] {
            let f = root.join(f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, "x").unwrap();
        }
        root
    }

    #[test]
    fn an_edit_by_hand_is_found_with_its_files() {
        let root = project();
        for (line, files, new) in [
            ("sed -i '' 's/a*/b/' src/a.rs", "src/a.rs", false),
            ("sed -Ei.bak 's/a/b/' src/a.rs && cat src/a.rs", "src/a.rs", false),
            ("cd src && perl -0pi -e 's/a\\nb/c/' a.rs ../src/b.rs", "src/a.rs src/b.rs", false),
            ("cat > src/a.rs <<'EOF'\nx > y; rm z\nEOF\ncargo fmt", "src/a.rs", false),
            ("cat <<EOF >> build.sh\noi\nEOF", "build.sh", false),
            ("mkdir -p src/n && cat > src/n/new.rs <<EOF\nfn x() {}\nEOF", "src/n/new.rs", true),
            ("echo oi >> build.sh", "build.sh", false),
            ("cd src && sed -i '' s/a/b/ a.rs; cd .. && (cd crates && ls)", "src/a.rs", false),
            ("printf 'a' | tee -a build.sh", "build.sh", false),
            ("python3 - <<'E'\np = 'src/a.rs'\ns = open(p).read()\nopen(p, 'w').write(s.replace('a', 'b'))\nE", "src/a.rs", false),
            ("python3 -c \"import pathlib; p = pathlib.Path('build.sh'); p.write_text('x')\"", "build.sh", false),
            ("node -e \"require('fs').writeFileSync('./src/b.rs', 'x')\"", "src/b.rs", false),
            ("python3 - <<'E'\nK = 'src/'\ndef sub(f, *ab): open(f, 'w').write(open(f).read().replace(*ab))\nsub(K + 'a.rs', 'x', 'y')\nsub(K + 'b.rs', 'y', 'z')\nsub(K + 'c.rs', 'z', 'w')\nsub('build.sh', 'w', 'x')\nE", "build.sh src/a.rs src/b.rs src/c.rs", false),
            ("cat > /tmp/p.py <<'E'\nopen(R + '/src/a.rs', mode='w').write('x')\nE\npython3 /tmp/p.py", "src/a.rs", false),
            ("python3 - <<'E'\ndef sub(f, a, b):\n    s = open(f).read()\n    open(f, 'w').write(s.replace(a, b))\nsub('src/a.rs', 'x', 'y')\nsub('src/b.rs', 'x', 'y')\nE", "src/a.rs src/b.rs", false),
        ] {
            let found = find(line, &root, &root).unwrap_or_else(|| panic!("not found: {line}"));
            assert_eq!((found.files.join(" ").as_str(), found.new), (files, new), "{line}");
        }
    }

    #[test]
    fn a_batch_a_reading_and_what_is_not_the_projects_run_free() {
        let root = project();
        for line in [
            "grep -rn x src | head",
            "sed -n 1,5p src/a.rs",
            "perl -ne 'print if /i/' src/a.rs",
            "perl -MList::Util -e 'print 1' src/a.rs",
            "grep -rlw x src | xargs perl -pi -e 's/x/y/g'",
            "sed -i '' 's/a/b/' crates/*/Cargo.toml",
            "for f in a b; do sed -i '' s/a/b/ src/$f.rs; done",
            "find src -name '*.rs' -exec sed -i '' s/a/b/ {} +",
            "sed -i '' s/a/b/ src/a.rs src/b.rs src/c.rs src/d.rs",
            "python3 - <<'E'\nimport glob\nfor f in glob.glob('src/*.rs'): open(f, 'w').write(open('build.sh').read())\nE",
            "python3 - <<'E'\nfor f in ['src/a.rs', 'src/b.rs',\n  'src/c.rs', 'src/d.rs']:\n    s = open(f).read()\n    open(f, 'w').write(s.replace('x', 'y'))\nE",
            "python3 - <<'E'\nimport sys\nsys.stdout.write(open('src/a.rs').read())\nE",
            "python3 - <<'E'\nout = '/tmp/x'\nopen(out, 'w').write(open('src/a.rs').read())\nopen('/tmp/y', 'w').write('src/b.rs')\nE",
            "sh build.sh > src/log.txt 2>&1",
            "echo go; go test ./... | grep x | tee src/log.txt",
            "cargo metadata > crates/x/Cargo.toml",
            "echo oi 2> src/a.rs",
            "echo a 2>&1 | tail",
            "echo oi > target/out.txt",
            "echo oi > /tmp/moe-by-hand-other.txt",
            "cd ~/other && echo oi > build.sh",
            "cd \"$D\" && echo oi > build.sh",
            "echo oi > ~/build.sh",
            "cat > /tmp/a.py <<'E'\nopen('src/a.rs')\nE",
            "cat src/a.rs > /tmp/x",
            "git log --format='%h > %s' build.sh",
            "echo $((1 << 4)) && cat <<< 'src/a.rs'",
        ] {
            assert_eq!(find(line, &root, &root), None, "{line}");
        }
    }

    #[test]
    fn a_line_that_only_reads_is_known() {
        let root = project();
        std::fs::File::create(root.join("huge.log")).unwrap().set_len(BIG + 1).unwrap();
        for line in [
            "cat src/a.rs",
            "sed -n 95,260p src/a.rs",
            "grep -rn 'fn x' -A45 src | head -20",
            "cd /tmp && f=$(ls -t *.txt | head -1); echo $f; grep -E 'a|b' $f | tail -20",
            "ls src; tail -n 5 ~/x.log 2>/dev/null",
        ] {
            assert!(only_reads(line, &root), "{line}");
        }
        for line in [
            "ls -t src | head -5",
            "git log | grep x",
            "git status && cat src/a.rs",
            "grep -c x src/a.rs | sort",
            "tail -f src/a.rs",
            "cat src/a.rs > /tmp/x",
            "sed -i '' s/a/b/ src/a.rs",
            "tail -5 huge.log",
            "echo oi | grep o",
            "ls",
            "ssh x cat /etc/hosts",
        ] {
            assert!(!only_reads(line, &root), "{line}");
        }
    }

    #[test]
    fn the_refusal_names_the_files_and_the_tool() {
        let edit = refusal(&ByHand { files: vec!["src/a.rs".into(), "src/b.rs".into()], new: false });
        assert!(edit.starts_with("DO NOT EDIT FILES THROUGH THE SHELL (src/a.rs, src/b.rs). Use Edit"), "{edit}");
        assert!(refusal(&ByHand { files: vec!["n.rs".into()], new: true }).contains("Use Write:"));
    }
}

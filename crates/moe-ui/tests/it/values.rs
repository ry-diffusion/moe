//! ADR 0135 item 4: a colour, a measure, a spring or a duration is written in `moe-kit` and nowhere else in the new interface.
//! Rune takes every measure and every time as a number with a point, so any such number is refused, wherever it goes. What is allowed: zero, a share
//! of the free space (`.grow(1.0)`), whole numbers (counts), and how long to wait for an answer (the constants of `model.rs`), which no part draws.

use std::path::{Path, PathBuf};

/// Names that make a value, wherever they show up.
const MAKERS: &[&str] = &[
    "Color::",
    "rgb(",
    "rgba(",
    "srgb(",
    "hsl(",
    "oklch(",
    "oklcha(",
    "hex(",
    "Shadow{",
    "Shadow::",
    "TextStyle",
    "Spring",
    "Curve",
    "Easing",
    "LoopSpec",
    "Sequence",
    "Beat",
    "Keyframe",
    "Transition",
    "Duration",
    "looping(",
    ".alpha(",
    "Kit::neutral",
    "KitMetrics",
    "time_scale(",
    // A whole number on its way to be a measure.
    "as f32",
    "as f64",
    "f32::from",
    "f64::from",
];

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The code of a file with no comments, nothing between quotes and no spaces between symbols. Words stay apart, so `pub const X` does not become
/// one name.
fn squeezed(source: &str) -> String {
    let c: Vec<char> = source.chars().collect();
    let at = |i: usize| c.get(i).copied().unwrap_or_default();
    let (mut out, mut i, mut gap) = (String::new(), 0, false);
    while i < c.len() {
        if at(i) == '/' && at(i + 1) == '/' {
            while i < c.len() && at(i) != '\n' {
                i += 1;
            }
        } else if at(i) == '/' && at(i + 1) == '*' {
            let mut depth = 0;
            loop {
                match (at(i), at(i + 1)) {
                    ('/', '*') => (depth, i) = (depth + 1, i + 2),
                    ('*', '/') => (depth, i) = (depth - 1, i + 2),
                    _ => i += 1,
                }
                if depth == 0 || i >= c.len() {
                    break;
                }
            }
            gap = true;
        } else if let Some(end) = quoted(&c, i) {
            out.push_str("\"\"");
            (i, gap) = (end, false);
        } else if at(i).is_whitespace() {
            (i, gap) = (i + 1, true);
        } else {
            if gap && is_word(at(i)) && out.chars().next_back().is_some_and(is_word) {
                out.push(' ');
            }
            out.push(at(i));
            (i, gap) = (i + 1, false);
        }
    }
    out
}

/// Where the text or character that starts at `i` ends, if one does.
fn quoted(c: &[char], i: usize) -> Option<usize> {
    let at = |i: usize| c.get(i).copied().unwrap_or_default();
    let word_before = i > 0 && is_word(at(i - 1));
    if at(i) == 'r' && (!word_before || at(i - 1) == 'b') {
        let hashes = (i + 1..).take_while(|j| at(*j) == '#').count();
        if at(i + 1 + hashes) == '"' {
            let closes = |j: &usize| at(*j) == '"' && (1..=hashes).all(|h| at(j + h) == '#');
            let end = (i + 2 + hashes..c.len()).find(closes)?;
            return Some(end + 1 + hashes);
        }
    }
    let mark = at(i);
    // `'a` alone is a lifetime.
    let text = mark == '"' || (mark == '\'' && (at(i + 1) == '\\' || at(i + 2) == '\''));
    if !text {
        return None;
    }
    let mut j = i + 1;
    while j < c.len() && at(j) != mark {
        j += if at(j) == '\\' { 2 } else { 1 };
    }
    Some(j + 1)
}

/// The numbers with a point written in `code` (or with `f32`, `f64` or an exponent, which is the same), other than zero. A field (`size.0`) and
/// the ends of a range of whole numbers (`0..8`) are not such numbers.
fn points(code: &str) -> Vec<String> {
    let c: Vec<char> = code.chars().collect();
    let at = |i: usize| c.get(i).copied().unwrap_or_default();
    let (mut found, mut i) = (Vec::new(), 0);
    while i < c.len() {
        let field = i > 0 && at(i - 1) == '.' && !(i > 1 && at(i - 2) == '.');
        if !at(i).is_ascii_digit() || (i > 0 && is_word(at(i - 1))) || field {
            i += 1;
            continue;
        }
        let start = i;
        let digits = |i: &mut usize| {
            while is_word(at(*i)) || (matches!(at(*i), '+' | '-') && at(*i - 1) == 'e') {
                *i += 1;
            }
        };
        digits(&mut i);
        if at(i) == '.' && at(i + 1) != '.' && !at(i + 1).is_alphabetic() {
            i += 1;
            digits(&mut i);
        }
        let n: String = c[start..i].iter().collect();
        let typed = n.contains("f32") || n.contains("f64");
        let float = !n.starts_with("0x")
            && (n.contains('.') || (n.contains('e') && !n.ends_with("size")) || typed);
        let value = n.trim_end_matches("f32").trim_end_matches("f64");
        if float && value.contains(|d| ('1'..='9').contains(&d)) {
            found.push(n);
        }
    }
    found
}

fn loose(source: &str) -> Vec<String> {
    let code = squeezed(source);
    let mut found: Vec<String> = MAKERS
        .iter()
        .filter(|m| {
            code.match_indices(**m).any(|(i, _)| {
                let own = m.starts_with(|c| !is_word(c));
                own || !code[..i].chars().next_back().is_some_and(is_word)
            })
        })
        .map(ToString::to_string)
        .collect();
    found.extend(points(&code.replace(".grow(1.0)", ".grow()")));
    found
}

/// `model.rs` without its `const NAME: f64 = 1.0;` lines: the waits for an answer. Anything else in it is checked like the rest.
fn without_waits(source: &str) -> String {
    let wait = |l: &str| {
        let l = l.trim().trim_start_matches("pub ");
        l.starts_with("const ") && l.contains("_AFTER: f64 = ")
    };
    source
        .lines()
        .filter(|l| !wait(l))
        .map(|l| format!("{l}\n"))
        .collect()
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The files of `moe-app` that are about the window.
const WINDOW: [&str; 7] = [
    "engine.rs",
    "main.rs",
    "owner.rs",
    "person.rs",
    "system.rs",
    "web.rs",
    "window.rs",
];

#[test]
fn no_value_is_written_outside_moe_kit() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for name in ["moe-ui", "moe-app"] {
        sources(&crates.join(name).join("src"), &mut files);
    }
    assert!(files.len() > 5, "{files:?}");
    for name in WINDOW {
        assert!(files.iter().any(|f| f.ends_with(name)), "{name} is gone");
    }
    for file in files {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        // Tests, which count time and points in made-up numbers.
        if name.ends_with("_tests.rs") {
            continue;
        }
        // Of the program, only what is about the window: the rest talks to the system and to plugins, with numbers and colours of theirs.
        let program = file.components().any(|c| c.as_os_str() == "moe-app");
        if program && !WINDOW.contains(&name.as_str()) {
            continue;
        }
        let mut source = std::fs::read_to_string(&file).unwrap();
        if name == "model.rs" {
            source = without_waits(&source);
        }
        let mut found = loose(&source);
        // The binary draws nothing: its only `Duration` is how long the network may take to answer.
        if program {
            found.retain(|f| f != "Duration");
        }
        assert!(
            found.is_empty(),
            "{}: {found:?} belongs in crates/moe-kit (values.rs or motion.rs)",
            file.display()
        );
    }
}

#[test]
fn the_check_sees_what_it_must_and_lets_the_rest_pass() {
    for bad in [
        "el().fill(Color::srgb(0x262626))",
        "el().fill(rgb(1, 2, 3))",
        "el().w(280.0)",
        "el().radius(SP_2 / 2.0)",
        "el().max_w(TALK_W * 0.8)",
        "el()\n    .padding(\n        12.0,\n    )",
        "el().absolute(0.0, 3.0)",
        "const PAD: f32 = 16.0;",
        "Spring::new(0.2, 0.0)",
        "let wait = Duration::from_millis(200);",
        "el().transition(Transition::opacity())",
        "text(x).font(TextStyle::new(14.0, 400.0))",
        "el().fill(k.c.text_base.alpha(0.5))",
        "icon(&icons::X, 24.0)",
        "list.virtual_rows(n, 52.0, key, row)",
        "el().translate(0.0, 4.0)",
        "el().delay(0.2)",
        "tx.after(0.5, f)",
        "el().hover_scale(1.05)",
        "el().inset(12.0)",
        "let w = 280.0; el().w(w)",
        "const SIZE: (f32, f32) = (1200.0, 800.0);",
        "pub const SLOW_AFTER: f64 = 10.0;",
        "el().grow(2.0)",
        "let w = 280f32;",
        "let w = 28e1;",
        "let w = 280.;",
        "el().w(280 as f32)",
        "el().w(f32::from(280u16))",
        "(0.0..280.0).contains(&x)",
        "let q = '\"'; el().w(280.0)",
        "let u = \"http://x\"; el().w(280.0)",
        "/* one */ el().w(280.0)",
    ] {
        assert!(!loose(bad).is_empty(), "it lets {bad} pass");
    }
    for good in [
        "el().w(SIDEBAR_W).gap(SP_2).grow(1.0).min_h(0.0)",
        "(0..8).map(|_| loading(k))",
        "// el().w(280.0)",
        "const PAGE: u32 = 200;",
        "let n = 20usize;",
        "/* el().w(280.0) */ el()",
        "let (w, h) = (size.0, size.1);",
        "let said = \"1.5 \\\" 2.5\";",
        "let said = r#\"a \" 1.5\"#;",
        "fn f<'a>(x: &'a str) -> &'a str { x }",
        "el().key(\"row-2\").size(DOT, DOT)",
        "cx.window_size()",
    ] {
        assert!(loose(good).is_empty(), "{good}: {:?}", loose(good));
    }
    let model = "pub const SLOW_AFTER: f64 = 10.0;\nlet w = 280.0;";
    assert_eq!(loose(&without_waits(model)), ["280.0"]);
}

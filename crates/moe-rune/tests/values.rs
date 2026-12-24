//! ADR 0135 item 4: a colour, a measure, a spring or a duration is written in `moe-kit` and nowhere else in the new interface.
//! What is allowed: zero, a share of the free space (`grow(1.0)`), counts, and how long to wait for an answer (`model.rs`), which no part draws.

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
];

/// Methods that take a measure; a number inside their parentheses is one.
const MEASURES: &[&str] = &[
    "w",
    "h",
    "min_w",
    "min_h",
    "max_w",
    "max_h",
    "w_frac",
    "h_frac",
    "size",
    "size_px",
    "width",
    "height",
    "side",
    "padding",
    "p",
    "px",
    "py",
    "pt",
    "pb",
    "pl",
    "pr",
    "m",
    "mx",
    "my",
    "mt",
    "mb",
    "ml",
    "mr",
    "gap",
    "gap_x",
    "gap_y",
    "radius",
    "border",
    "outline",
    "absolute",
    "pin",
    "offset",
    "opacity",
    "layer_opacity",
    "scale",
    "press_scale",
    "backdrop_blur",
    "blur",
    "lh",
    "tracking",
    "clip_rounded",
    "clip_soft",
    "lines",
];

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The code of a file with no comments and no spaces between symbols. Words stay apart, so `pub const X` does not become one name.
fn squeezed(source: &str) -> String {
    let mut out = String::new();
    for line in source.lines() {
        let code = line.split("//").next().unwrap_or_default();
        let mut gap = true;
        for c in code.chars() {
            if c.is_whitespace() {
                gap = true;
                continue;
            }
            if gap && is_word(c) && out.chars().next_back().is_some_and(is_word) {
                out.push(' ');
            }
            gap = false;
            out.push(c);
        }
    }
    out
}

/// The numbers written in `code`, without those that are part of a name (`SP_2`) and without text between quotes.
fn numbers(code: &str) -> Vec<String> {
    let (mut found, mut quoted, mut before) = (Vec::new(), false, ' ');
    let mut chars = code.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            quoted = !quoted;
        } else if !quoted && c.is_ascii_digit() && !is_word(before) && before != '.' {
            let mut n = c.to_string();
            while let Some(d) = chars.next_if(|d| is_word(*d) || *d == '.') {
                n.push(d);
            }
            before = '0';
            found.push(n);
            continue;
        }
        before = c;
    }
    found
}

/// What is inside the parenthesis opened right before `code`.
fn inside(code: &str) -> &str {
    let mut depth = 1;
    for (i, c) in code.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return &code[..i];
        }
    }
    code
}

fn is_zero(n: &str) -> bool {
    n.trim_end_matches("f32")
        .trim_matches(['0', '.', '_'])
        .is_empty()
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
    for name in MEASURES {
        let call = format!(".{name}(");
        for (i, _) in code.match_indices(&call) {
            let args = inside(&code[i + call.len()..]);
            if numbers(args).iter().any(|n| !is_zero(n)) {
                found.push(format!("{call}{args})"));
            }
        }
    }
    // Rune measures in f32, so a number given that type is a measure with a name.
    for (i, _) in code.match_indices("f32=") {
        let value = code[i + 4..].split(';').next().unwrap_or_default();
        if !numbers(value).is_empty() {
            found.push(format!("f32={value}"));
        }
    }
    found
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

#[test]
fn no_value_is_written_outside_moe_kit() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for name in ["moe-rune", "moe-rune-app"] {
        sources(&crates.join(name).join("src"), &mut files);
    }
    assert!(files.len() > 5, "{files:?}");
    for file in files {
        let mut found = loose(&std::fs::read_to_string(&file).unwrap());
        // The binary draws nothing: its only `Duration` is how long the network may take to answer.
        if file.components().any(|c| c.as_os_str() == "moe-rune-app") {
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
    ] {
        assert!(!loose(bad).is_empty(), "it lets {bad} pass");
    }
    for good in [
        "el().w(SIDEBAR_W).gap(SP_2).grow(1.0).min_h(0.0)",
        "(0..8).map(|_| skeleton(k, 2))",
        "// el().w(280.0)",
        "const PAGE: u32 = 200;",
        "pub const SLOW_AFTER: f64 = 10.0;",
        "el().key(\"row-2\").size(DOT, DOT)",
        "cx.window_size()",
    ] {
        assert!(loose(good).is_empty(), "{good}: {:?}", loose(good));
    }
}

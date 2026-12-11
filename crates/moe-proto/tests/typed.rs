//! The ratchet of ADR 0058: no public type, field or signature of `moe-proto` names `serde_json::Value` or
//! `serde_json::Map`. A `Value` may live inside a function body (the lenient `Event::decode` needs one); it may not be
//! part of what a caller sees, because every caller then decodes it its own way.
//!
//! The scan is textual and deliberately strict: inside a `pub` struct, enum or trait, and on a `pub fn`, `pub type`,
//! `pub const` or `pub static` signature, the words `Value` and `Map` are forbidden. A false positive is fixed by
//! renaming, not by an exception.

use std::fs;
use std::path::PathBuf;

/// Where the scan found one, as `file:line: text`.
fn offenders(file: &str, src: &str) -> Vec<String> {
    let mut out = Vec::new();
    // Brace depth of the `pub` type or trait body we are in (0 when outside one), and whether a `pub fn` signature is open.
    let (mut depth, mut sig_open) = (0i32, false);
    for (n, raw) in src.lines().enumerate() {
        let line = raw.split("//").next().unwrap_or("");
        let t = line.trim_start();
        let opens_decl = t.starts_with("pub struct ") || t.starts_with("pub enum ") || t.starts_with("pub trait ");
        let one_line_decl = t.starts_with("pub fn ") || t.starts_with("pub type ") || t.starts_with("pub const ") || t.starts_with("pub static ");
        let in_decl = depth > 0 || opens_decl || sig_open || one_line_decl;
        if in_decl && names_value_or_map(line) {
            out.push(format!("{file}:{}: {}", n + 1, raw.trim()));
        }
        if depth > 0 || opens_decl {
            depth += i32::try_from(line.matches('{').count()).unwrap() - i32::try_from(line.matches('}').count()).unwrap();
            if opens_decl && !line.contains('{') && line.trim_end().ends_with(';') {
                depth = 0; // a unit or tuple struct on one line
            }
        }
        if one_line_decl {
            sig_open = !line.contains('{') && !line.trim_end().ends_with(';');
        } else if sig_open && (line.contains('{') || line.trim_end().ends_with(';')) {
            sig_open = false;
        }
    }
    out
}

fn names_value_or_map(line: &str) -> bool {
    line.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|w| w == "Value" || w == "Map")
}

#[test]
fn no_public_type_or_signature_names_value_or_map() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut bad = Vec::new();
    let mut files = 0;
    for e in fs::read_dir(&dir).unwrap() {
        let path = e.unwrap().path();
        if path.extension().is_some_and(|x| x == "rs") {
            files += 1;
            // Test modules at the bottom of a file may build JSON freely.
            let src = fs::read_to_string(&path).unwrap();
            let src = src.split("#[cfg(test)]").next().unwrap();
            bad.extend(offenders(&path.file_name().unwrap().to_string_lossy(), src));
        }
    }
    assert!(files >= 8, "the scan found only {files} source files: it moved");
    assert!(bad.is_empty(), "a public item of moe-proto names serde_json Value or Map (ADR 0058):\n{}", bad.join("\n"));
}

/// The scan itself: it must catch each way a public item can leak a `Value`.
#[test]
fn the_scan_catches_what_it_should() {
    let leaks = [
        "pub struct A { pub x: serde_json::Value }",
        "pub struct A {\n    pub x: Option<serde_json::Map<String, u8>>,\n}",
        "pub enum E {\n    V {\n        data: Value,\n    },\n}",
        "pub fn f(v: Value) -> u8 {\n    1\n}",
        "pub fn f(\n    v: u8,\n) -> Map<String, u8> {\n    todo!()\n}",
        "pub type T = Value;",
    ];
    for src in leaks {
        assert!(!offenders("x.rs", src).is_empty(), "missed: {src}");
    }
    let fine = [
        "pub struct A { pub x: String }\nfn private(v: Value) {}\nimpl A {\n    pub fn f(&self) {\n        let v: Value = todo!();\n    }\n}",
        "pub(crate) fn g(v: Value) {}",
        "pub struct A {\n    pub x: u8, // a Value in a comment\n}",
    ];
    for src in fine {
        assert!(offenders("x.rs", src).is_empty(), "false positive: {src}");
    }
}

/// Types the protocol carries from `moe-core` that still hold a `Value`. The list can only shrink: a new entry fails review.
/// Empty since card #498: `Tool.input` is the opaque `ToolInput` newtype, so no moe-core type on the wire holds a `Value`.
const CORE_EXCEPTIONS: &[&str] = &[];

#[test]
fn the_moe_core_exceptions_are_the_named_ones() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../moe-core/src/transcript");
    let mut found = Vec::new();
    for file in ["items.rs", "tools.rs", "permission.rs", "mod.rs", "rev.rs"] {
        let Ok(src) = fs::read_to_string(dir.join(file)) else { continue };
        let src = src.split("#[cfg(test)]").next().unwrap();
        let mut ty = String::new();
        for line in src.lines() {
            let t = line.trim_start();
            if let Some(rest) = t.strip_prefix("pub struct ").or_else(|| t.strip_prefix("pub enum ")) {
                ty = rest.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_string();
            }
            // `above_prompt` is `#[serde(skip)]`: it never goes on the wire.
            // A tuple newtype's inner field is private unless written `(pub ...)`: `ToolInput(Value)` is the opaque shape (card #498).
            let private_newtype = (t.starts_with("pub struct ") || t.starts_with("pub enum ")) && !t.contains("(pub ");
            if t.starts_with("pub ") && !t.starts_with("pub fn") && !t.contains("above_prompt") && !private_newtype && names_value_or_map(t) {
                found.push(format!("{ty}.{}", t.trim_start_matches("pub ").split(':').next().unwrap_or("")));
            }
        }
    }
    assert_eq!(found, CORE_EXCEPTIONS, "a moe-core type the protocol carries gained or lost a Value field (ADR 0058)");
}

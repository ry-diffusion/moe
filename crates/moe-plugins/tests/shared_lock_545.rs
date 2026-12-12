//! Card #545: the `Mutex<Shared>` the shell reads every frame is never held across a call into a plugin's wasm. A plugin that runs long (up to its
//! epoch budget) would otherwise hold the lock and freeze the UI thread that wants the bands or the busy flag. This reads the source: in every
//! place a guard of that mutex is bound with `let`, nothing until the end of its block may call the wasm (`.call_*(` on a plugin's handler or
//! `store`); a lock taken and dropped in one statement is checked on its line.

use std::path::Path;

/// The wasm entry points the plugin host calls: the generated `call_*` methods of the component bindings, which take the plugin's `Store`.
const WASM_CALLS: [&str; 3] = [".call_", "&mut l.store", "&mut self.store"];

fn check(file: &str, live: &str) -> Vec<String> {
    let lines: Vec<&str> = live.lines().collect();
    let mut bad = vec![];
    for (n, line) in lines.iter().enumerate() {
        let t = line.trim();
        if t.starts_with("//") || !(t.contains("shared.lock()") || t.contains("sh.lock()")) {
            continue;
        }
        let wasm = |l: &str| WASM_CALLS.iter().any(|w| l.contains(w));
        if wasm(t) {
            bad.push(format!("{file}:{}: {t}", n + 1));
        }
        // A guard kept in a binding lives to the end of the block it is in.
        if t.starts_with("let ") {
            let indent = line.len() - line.trim_start().len();
            for (m, next) in lines.iter().enumerate().skip(n + 1) {
                let ni = next.len() - next.trim_start().len();
                if !next.trim().is_empty() && ni < indent {
                    break;
                }
                if wasm(next.trim()) && !next.trim().starts_with("//") {
                    bad.push(format!("{file}:{}: a wasm call under the guard of line {}: {}", m + 1, n + 1, next.trim()));
                }
            }
        }
    }
    bad
}

#[test]
fn no_critical_section_of_the_shared_mutex_calls_wasm() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut bad = vec![];
    let mut seen = 0;
    for f in ["lib.rs", "exec.rs", "mcp.rs", "i18n.rs"] {
        let text = std::fs::read_to_string(src.join(f)).unwrap();
        // The unit tests at the bottom drive the plugins on purpose.
        let live = text.split("#[cfg(test)]").next().unwrap_or_default();
        seen += live.lines().filter(|l| l.contains("shared.lock()")).count();
        bad.extend(check(f, live));
    }
    assert!(seen > 10, "the scan saw only {seen} lock sites: it no longer finds the mutex");
    assert!(bad.is_empty(), "a Shared critical section calls the wasm: {bad:#?}");
}

#[test]
fn the_scan_catches_a_wasm_call_under_a_guard() {
    let held = "fn f() {\n    let mut sh = self.shared.lock().unwrap();\n    l.plugin.handler().call_on_event(&mut l.store, e);\n}\n";
    assert_eq!(check("x.rs", held).len(), 1);
    let fine = "fn f() {\n    {\n        let mut sh = self.shared.lock().unwrap();\n        sh.version += 1;\n    }\n    l.plugin.handler().call_on_event(&mut l.store, e);\n}\n";
    assert_eq!(check("x.rs", fine), Vec::<String>::new());
}

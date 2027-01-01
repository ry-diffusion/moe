//! Which of FigCraft's commands an agent may give to the page of a design (ADR 0230). It is a list of what is let in, by the names of the pinned
//! version: what is not here is refused, and so is whatever a newer one brings. Below it is the wall that does not depend on any list: the
//! page's origin, its CSP and the door it is at.

use serde_json::Value;

/// Groups that only read or change the design they are given.
const GROUPS: [&str; 42] = [
    "align", "annotation", "arrange", "bool", "codeConnect", "command", "comment", "component", "data", "design", "devMode", "devResource", "distribute", "document", "edit", "effect", "export", "fill", "font", "frame", "grid", "guide",
    "image", "inspect", "instance", "layers", "layout", "measure", "motion", "node", "object", "page", "paint", "proto", "responsive", "section", "select", "selection", "shape", "stroke", "style", "text",
];
const MORE: [&str; 4] = ["shapeBuilder", "transform", "variable", "vector"];

/// Of those groups, what leaves the design: to another program, to the clipboard, to a link, to another file, to a video. And what would run a
/// command that is not looked at here (`text.preview`, `edit.repeat`).
const NOT: [&str; 29] = [
    "component.goToMain", "component.returnToInstance", "document.followLink", "edit.copy", "edit.copyProperties", "edit.cut", "edit.paste", "edit.pasteCss", "edit.pasteDesignLayers", "edit.pasteOver", "edit.pasteProperties", "edit.pasteReplace", "edit.pickColor",
    "edit.repeat", "image.editInPhotoCraft", "image.syncEdits", "motion.export", "proto.closePreview", "proto.link", "proto.linkNotice", "proto.present", "proto.presentOptions", "proto.preview", "text.endPreview", "text.loadFont", "text.openLink", "text.preview",
    "text.rescanFonts", "comment.prompt",
];

/// What changes nothing in the design: all that an agent whose contract leaves the file out may ask. `select.*` is of its own page.
const READS: [&str; 45] = [
    "annotation.categories", "annotation.list", "codeConnect.export", "codeConnect.list", "comment.link", "comment.list", "comment.people", "component.list", "component.map", "component.properties", "design.assert", "design.audit", "design.rules", "devMode.measurements",
    "devResource.list", "document.inspect", "document.pluginData", "frame.presets", "help", "image.data", "image.presets", "inspect.assets", "inspect.code", "inspect.componentCode", "inspect.contrast", "inspect.designContext", "inspect.exportUno",
    "inspect.properties", "instance.exposed", "measure.distances", "measure.padding", "node.find", "node.get", "page.list", "page.select", "paint.documentColors", "proto.evaluate", "responsive.list", "selection.colors", "style.list", "text.fonts",
    "text.missingFonts", "text.usedFonts", "variable.export", "variable.list",
];

/// These take the outline of a shape in `path`; for every other it is a file, and a page has none.
const OUTLINE: [&str; 3] = ["node.create", "node.set", "vector.create"];
const DEEPEST: usize = 4;

/// Whether `name` is one an agent may give.
pub fn is_let_in(name: &str) -> bool {
    let group = name.split_once('.').map_or("", |(group, _)| group);
    matches!(name, "help" | "document.inspect") || ((GROUPS.contains(&group) || MORE.contains(&group)) && !NOT.contains(&name))
}

/// Looks at a command and at the ones inside it. `Ok(true)`: it changes the design.
pub fn check(name: &str, params: &Value) -> Result<bool, String> {
    look(name, params, 0)
}

fn look(name: &str, params: &Value, deep: usize) -> Result<bool, String> {
    if !is_let_in(name) {
        return Err(format!("{name:?} is not a command for a design here: an agent works inside one file of its project, and nothing of it opens, saves, shares or leaves that file. design_run with \"help\" lists the commands there are"));
    }
    if !(params.is_null() || params.is_object()) {
        return Err(format!("the params of {name} are an object"));
    }
    if !params["dir"].is_null() || (!params["path"].is_null() && !OUTLINE.contains(&name)) {
        return Err(format!("{name} cannot read or write a file by its path here: give the bytes in \"data\" (base64), or leave it out to get them in the answer"));
    }
    if name != "command.batch" {
        return Ok(!(name.starts_with("select.") || READS.contains(&name)));
    }
    let steps = params["commands"].as_array().ok_or("command.batch takes its commands in a list")?;
    if deep >= DEEPEST {
        return Err("too many batches one inside the other".into());
    }
    let mut changes = false;
    for step in steps {
        let name = step["command"].as_str().ok_or("each command of a batch has its name in \"command\"")?;
        if matches!(name, "help" | "document.inspect") {
            return Err(format!("{name} goes on its own, not in a batch"));
        }
        changes |= look(name, &step["params"], deep + 1)?;
    }
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Every command of the pinned version, as its page gives them. With a new version: take them again and look at what came.
    const ALL: &str = include_str!("commands-0.21.0.txt");

    #[test]
    fn the_list_is_of_the_pinned_version_and_every_name_in_it_is_there() {
        assert_eq!(super::super::install::VERSION, "0.21.0", "look at the commands of the new version, and make the file again");
        let all: Vec<&str> = ALL.lines().collect();
        assert_eq!(all.len(), 802);
        let own = ["help", "document.inspect"];
        for name in NOT.iter().chain(&READS).chain(&OUTLINE).filter(|n| !own.contains(n)) {
            assert!(all.contains(name), "{name}");
        }
        for group in GROUPS.iter().chain(&MORE) {
            assert!(all.iter().any(|n| n.split('.').next() == Some(group)), "{group}");
        }
        assert!(READS.iter().all(|n| is_let_in(n)));
    }

    /// Card MOE-1585: no command reaches the network, another file, another program or Moe.
    #[test]
    fn what_leaves_the_design_is_refused_by_name() {
        let out = ["agent", "app", "board", "branch", "collab", "designSystem", "dev", "doc", "file", "help", "libraries", "library", "plugin", "plugins", "pref", "projects", "session", "tabGroup", "template", "tool", "version", "view", "widget", "window"];
        let mut seen = 0;
        for name in ALL.lines().filter(|n| out.contains(&n.split('.').next().unwrap())) {
            seen += 1;
            assert!(check(name, &Value::Null).is_err(), "{name}");
        }
        assert!(seen > 200, "{seen}");
        for name in NOT.iter().chain(&["", ".", "node", "nothing.at.all", "ui.input", "engine.execute", "app.quit", "window.new", "File.saveAs", " file.saveAs", "collab.join"]) {
            assert!(check(name, &json!({})).is_err(), "{name}");
        }
        for name in ALL.lines().filter(|n| is_let_in(n)) {
            for word in ["publish", "server", "open", "download", "clipboard", "save", "join", "share", "rescan"] {
                let fine = ["image.savePreset", "component.hideWhenPublishing", "page.setOpening", "comment.open", "vector.join", "vector.smoothJoin", "vector.edit.strokeJoin"];
                assert!(!name.to_lowercase().contains(word) || fine.contains(&name), "{name}");
            }
        }
    }

    #[test]
    fn a_command_inside_another_is_looked_at_too() {
        let batch = |steps: Value| json!({ "commands": steps });
        let bad = json!({"command": "collab.publish", "params": {"server": "wss://example.com"}});
        assert!(check("command.batch", &batch(json!([{"command": "node.create"}, bad]))).unwrap_err().contains("collab.publish"));
        let inner = batch(json!([bad]));
        assert!(check("command.batch", &batch(json!([{"command": "command.batch", "params": inner}]))).unwrap_err().contains("collab.publish"));
        for odd in [json!({}), json!({"commands": "[]"}), batch(json!(["collab.join"])), batch(json!([{"id": "collab.join"}])), batch(json!([{"command": "document.inspect"}]))] {
            assert!(check("command.batch", &odd).is_err(), "{odd}");
        }
        let deep = (0..8).fold(batch(json!([])), |inner, _| batch(json!([{"command": "command.batch", "params": inner}])));
        assert!(check("command.batch", &deep).is_err());
        assert_eq!(check("command.batch", &batch(json!([{"command": "node.get", "params": {"id": 1}}]))), Ok(false));
        assert_eq!(check("command.batch", &batch(json!([{"command": "node.get"}, {"command": "fill.set"}]))), Ok(true));
    }

    #[test]
    fn a_file_is_never_named_by_its_path() {
        for (name, params) in [("image.place", json!({"path": "/etc/hosts"})), ("component.playground", json!({"path": "x.png"})), ("inspect.exportUno", json!({"dir": "/tmp"})), ("variable.import", json!({"path": "a"})), ("motion.audio", json!({"path": "a.wav"}))] {
            assert!(check(name, &params).unwrap_err().contains("by its path"), "{name}");
        }
        assert_eq!(check("node.create", &json!({"type": "path", "path": "M0 0L10 10"})), Ok(true));
        assert!(check("node.create", &json!([1])).is_err());
    }

    #[test]
    fn what_only_reads_is_known() {
        for name in ["document.inspect", "node.get", "select.set", "help", "variable.list"] {
            assert_eq!(check(name, &Value::Null), Ok(false), "{name}");
        }
        for name in ["node.set", "edit.undo", "fill.set", "comment.add", "text.set"] {
            assert_eq!(check(name, &Value::Null), Ok(true), "{name}");
        }
    }
}

//! Card MOE-1224: the plugins through a real client of the hub: the list, on and off, the folder and a new one. The folder is the tests' own.

use moe_host::agent_event::UiEffect;
use moe_host::settings::{Settings, data_dir};
use moe_proto::{Command, ErrorCode, PluginInfo, Plugins, Reason, Reply};

use crate::stage2_1124::{Rig, rig, s};

fn list(r: &mut Rig) -> Plugins {
    match r.ask(Command::ListPlugins) {
        Ok(Reply::Plugins(p)) => p,
        other => panic!("{other:?}"),
    }
}

fn tool(r: &mut Rig) -> PluginInfo {
    list(r).plugins.into_iter().find(|p| p.name == "tool").expect("the user's plugin")
}

fn turn(name: &str, on: bool) -> Command {
    Command::SetPluginEnabled { name: s(name), on }
}

#[test]
fn a_plugin_is_turned_on_with_the_permissions_the_list_shows() {
    let dir = data_dir().join("plugins/tool");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("plugin.json"), r#"{"name":"tool","version":"1.2.0","description":"A tool","permissions":["ui"]}"#).unwrap();
    std::fs::write(dir.join("plugin.wasm"), b"\0asm").unwrap();
    let mut r = rig("1224-plugins", true);
    r.host(|h| {
        let (none, no) = (std::collections::BTreeMap::new(), std::collections::BTreeMap::new());
        h.plugins = moe_plugins::Host::start(std::path::Path::new("/nonexistent"), &data_dir().join("plugins"), &none, &no, "en");
    });
    let t = tool(&mut r);
    assert_eq!((t.version.as_str(), t.enabled, t.builtin, t.permissions), ("1.2.0", false, false, vec![s("ui")]));
    r.ok(turn("tool", true));
    assert!(tool(&mut r).enabled);
    assert!(r.done.lock().unwrap().ui_effects.iter().any(|e| matches!(e, UiEffect::PluginsChanged)), "the window hears of it");
    moe_host::store::flush();
    let saved = Settings::load();
    assert_eq!((saved.plugins.get("tool"), saved.plugin_approved.get("tool")), (Some(&true), Some(&vec![s("ui")])));
    r.ok(turn("tool", false));
    assert!(!tool(&mut r).enabled);
    r.refused(turn("nobody", true), ErrorCode::NotFound, Reason::PluginNotFound);
    r.refused(Command::CreatePlugin { name: s("tool") }, ErrorCode::Conflict, Reason::NameTaken);
}

#[test]
fn a_new_plugin_is_made_from_the_template_and_never_over_another() {
    let mut r = rig("1224-new-plugin", false);
    let made = r.ask(Command::CreatePlugin { name: s("my-plugin") });
    let dir = data_dir().join("plugins").join("my-plugin");
    assert!(matches!(&made, Ok(Reply::PluginCreated(p)) if p.path == dir.display().to_string()), "{made:?}");
    for file in ["package.json", "plugin.json", "tsconfig.json", "src/index.ts"] {
        assert!(!std::fs::read_to_string(dir.join(file)).unwrap().contains("__NAME__"), "{file}");
    }
    assert!(std::fs::read_to_string(dir.join("plugin.json")).unwrap().contains("\"my-plugin\""));
    std::fs::write(dir.join("src/index.ts"), "mine").unwrap();
    r.refused(Command::CreatePlugin { name: s("my-plugin") }, ErrorCode::Conflict, Reason::NameTaken);
    assert_eq!(std::fs::read_to_string(dir.join("src/index.ts")).unwrap(), "mine");
    for bad in ["", "../out", "My Plugin", "-x", "a/b"] {
        r.refused(Command::CreatePlugin { name: s(bad) }, ErrorCode::BadRequest, Reason::NameInvalid);
    }
    r.ok(Command::OpenPluginsFolder);
    assert_eq!(list(&mut r).folder, data_dir().join("plugins").display().to_string());
}

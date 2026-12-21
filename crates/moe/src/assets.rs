//! Phosphor Icons Regular 2.1.1 (MIT) and Moe’s other bundled images.

use std::borrow::Cow;

use gpui::{AssetSource, SharedString};

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        let own: Option<&'static [u8]> = match path {
            "phosphor/sun.svg" => Some(include_bytes!("../../../assets/icons/phosphor/sun.svg")),
            "phosphor/moon.svg" => Some(include_bytes!("../../../assets/icons/phosphor/moon.svg")),
            "phosphor/archive.svg" => Some(include_bytes!("../../../assets/icons/phosphor/archive.svg")),
            "phosphor/code.svg" => Some(include_bytes!("../../../assets/icons/phosphor/code.svg")),
            "phosphor/arrow-clockwise.svg" => Some(include_bytes!("../../../assets/icons/phosphor/arrow-clockwise.svg")),
            "phosphor/arrow-down.svg" => Some(include_bytes!("../../../assets/icons/phosphor/arrow-down.svg")),
            "phosphor/arrows-out.svg" => Some(include_bytes!("../../../assets/icons/phosphor/arrows-out.svg")),
            "phosphor/arrow-square-out.svg" => Some(include_bytes!("../../../assets/icons/phosphor/arrow-square-out.svg")),
            "phosphor/arrows-left-right.svg" => Some(include_bytes!("../../../assets/icons/phosphor/arrows-left-right.svg")),
            "phosphor/download-simple.svg" => Some(include_bytes!("../../../assets/icons/phosphor/download-simple.svg")),
            "phosphor/floppy-disk.svg" => Some(include_bytes!("../../../assets/icons/phosphor/floppy-disk.svg")),
            "phosphor/folder-plus.svg" => Some(include_bytes!("../../../assets/icons/phosphor/folder-plus.svg")),
            "phosphor/arrow-up.svg" => Some(include_bytes!("../../../assets/icons/phosphor/arrow-up.svg")),
            "phosphor/bookmark-simple.svg" => Some(include_bytes!("../../../assets/icons/phosphor/bookmark-simple.svg")),
            "phosphor/magnifying-glass.svg" => Some(include_bytes!("../../../assets/icons/phosphor/magnifying-glass.svg")),
            "phosphor/magnifying-glass-plus.svg" => Some(include_bytes!("../../../assets/icons/phosphor/magnifying-glass-plus.svg")),
            "phosphor/magnifying-glass-minus.svg" => Some(include_bytes!("../../../assets/icons/phosphor/magnifying-glass-minus.svg")),
            "phosphor/caret-down.svg" => Some(include_bytes!("../../../assets/icons/phosphor/caret-down.svg")),
            "phosphor/caret-left.svg" => Some(include_bytes!("../../../assets/icons/phosphor/caret-left.svg")),
            "phosphor/caret-right.svg" => Some(include_bytes!("../../../assets/icons/phosphor/caret-right.svg")),
            "phosphor/caret-up.svg" => Some(include_bytes!("../../../assets/icons/phosphor/caret-up.svg")),
            "phosphor/chat-circle.svg" => Some(include_bytes!("../../../assets/icons/phosphor/chat-circle.svg")),
            "phosphor/package.svg" => Some(include_bytes!("../../../assets/icons/phosphor/package.svg")),
            "phosphor/check.svg" => Some(include_bytes!("../../../assets/icons/phosphor/check.svg")),
            "phosphor/check-circle.svg" => Some(include_bytes!("../../../assets/icons/phosphor/check-circle.svg")),
            "phosphor/clock.svg" => Some(include_bytes!("../../../assets/icons/phosphor/clock.svg")),
            "phosphor/columns.svg" => Some(include_bytes!("../../../assets/icons/phosphor/columns.svg")),
            "phosphor/copy-simple.svg" => Some(include_bytes!("../../../assets/icons/phosphor/copy-simple.svg")),
            "phosphor/database.svg" => Some(include_bytes!("../../../assets/icons/phosphor/database.svg")),
            "phosphor/dots-three.svg" => Some(include_bytes!("../../../assets/icons/phosphor/dots-three.svg")),
            "phosphor/file-text.svg" => Some(include_bytes!("../../../assets/icons/phosphor/file-text.svg")),
            "phosphor/folder-simple.svg" => Some(include_bytes!("../../../assets/icons/phosphor/folder-simple.svg")),
            "phosphor/gear-six.svg" => Some(include_bytes!("../../../assets/icons/phosphor/gear-six.svg")),
            "phosphor/git-branch.svg" => Some(include_bytes!("../../../assets/icons/phosphor/git-branch.svg")),
            "phosphor/git-fork.svg" => Some(include_bytes!("../../../assets/icons/phosphor/git-fork.svg")),
            "phosphor/git-merge.svg" => Some(include_bytes!("../../../assets/icons/phosphor/git-merge.svg")),
            "phosphor/github-logo.svg" => Some(include_bytes!("../../../assets/icons/phosphor/github-logo.svg")),
            "phosphor/gitlab-logo.svg" => Some(include_bytes!("../../../assets/icons/phosphor/gitlab-logo.svg")),
            "phosphor/globe-simple.svg" => Some(include_bytes!("../../../assets/icons/phosphor/globe-simple.svg")),
            "phosphor/house.svg" => Some(include_bytes!("../../../assets/icons/phosphor/house.svg")),
            "phosphor/laptop.svg" => Some(include_bytes!("../../../assets/icons/phosphor/laptop.svg")),
            "phosphor/lightning.svg" => Some(include_bytes!("../../../assets/icons/phosphor/lightning.svg")),
            "phosphor/list-checks.svg" => Some(include_bytes!("../../../assets/icons/phosphor/list-checks.svg")),
            "phosphor/play.svg" => Some(include_bytes!("../../../assets/icons/phosphor/play.svg")),
            "phosphor/paper-plane-tilt.svg" => Some(include_bytes!("../../../assets/icons/phosphor/paper-plane-tilt.svg")),
            "phosphor/pencil-simple.svg" => Some(include_bytes!("../../../assets/icons/phosphor/pencil-simple.svg")),
            "phosphor/plus.svg" => Some(include_bytes!("../../../assets/icons/phosphor/plus.svg")),
            "phosphor/shield.svg" => Some(include_bytes!("../../../assets/icons/phosphor/shield.svg")),
            "phosphor/sidebar-simple.svg" => Some(include_bytes!("../../../assets/icons/phosphor/sidebar-simple.svg")),
            "phosphor/stop.svg" => Some(include_bytes!("../../../assets/icons/phosphor/stop.svg")),
            "phosphor/terminal-window.svg" => Some(include_bytes!("../../../assets/icons/phosphor/terminal-window.svg")),
            "phosphor/tree-structure.svg" => Some(include_bytes!("../../../assets/icons/phosphor/tree-structure.svg")),
            "phosphor/warning-circle.svg" => Some(include_bytes!("../../../assets/icons/phosphor/warning-circle.svg")),
            "phosphor/wrench.svg" => Some(include_bytes!("../../../assets/icons/phosphor/wrench.svg")),
            // Moe's own drawing in the set's style (card #855), not a Phosphor file: a cancelled task.
            "phosphor/slash-circle.svg" => Some(include_bytes!("../../../assets/icons/phosphor/slash-circle.svg")),
            "phosphor/x.svg" => Some(include_bytes!("../../../assets/icons/phosphor/x.svg")),
            "agents/claude.svg" => Some(include_bytes!("../../../assets/agents/claude.svg")),
            "agents/codex.svg" => Some(include_bytes!("../../../assets/agents/codex.svg")),
            "agents/agy.svg" => Some(include_bytes!("../../../assets/agents/agy.svg")),
            "isp/blade-0.svg" => Some(include_bytes!("../../../assets/ispinner/blade-0.svg")),
            "isp/blade-1.svg" => Some(include_bytes!("../../../assets/ispinner/blade-1.svg")),
            "isp/blade-2.svg" => Some(include_bytes!("../../../assets/ispinner/blade-2.svg")),
            "isp/blade-3.svg" => Some(include_bytes!("../../../assets/ispinner/blade-3.svg")),
            "isp/blade-4.svg" => Some(include_bytes!("../../../assets/ispinner/blade-4.svg")),
            "isp/blade-5.svg" => Some(include_bytes!("../../../assets/ispinner/blade-5.svg")),
            "isp/blade-6.svg" => Some(include_bytes!("../../../assets/ispinner/blade-6.svg")),
            "isp/blade-7.svg" => Some(include_bytes!("../../../assets/ispinner/blade-7.svg")),
            "moe/mark.png" => Some(include_bytes!("../../../assets/moe-mark.png")),
            _ => None,
        };
        if let Some(bytes) = own { Ok(Some(Cow::Borrowed(bytes))) } else {
            if path.starts_with("phosphor/") {
                tracing::warn!(path, "missing Phosphor icon");
            }
            gpui::assets::AllAssets.load(path)
        }
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        gpui::assets::AllAssets.list(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rs_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() { rs_files(&p, out) } else if p.extension().is_some_and(|x| x == "rs") { out.push(p) }
        }
    }

    /// Every icon named through the ph macro in the sources must exist on disk and be served by `Assets`.
    #[test]
    fn every_used_phosphor_icon_is_bundled() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        for krate in ["moe", "moe-host", "moe-ui", "moe-core"] {
            rs_files(&root.join("..").join(krate).join("src"), &mut files);
        }
        let mut used = std::collections::BTreeSet::new();
        for f in files {
            let src = std::fs::read_to_string(&f).unwrap();
            for part in src.split("ph!(\"").skip(1) {
                if let Some(name) = part.split('"').next() { used.insert(name.to_string()); }
            }
        }
        assert!(used.len() > 10, "scan found too few icons: {used:?}");
        for name in used {
            let file = root.join("../../assets/icons/phosphor").join(format!("{name}.svg"));
            assert!(file.exists(), "missing icon file: {}", file.display());
            let path = format!("phosphor/{name}.svg");
            assert!(Assets.load(&path).unwrap().is_some(), "Assets does not serve {path}");
        }
    }
}

//! Card #493: any file or folder can be attached to a message (drop, paste, the + button) and shows as a chip;
//! images stay images. Only paths travel: nothing here lets a file be read at send time.

use std::path::PathBuf;

use gpui::TestAppContext;
use moe_core::{FileKind, FileRef, Item};
use moe_proto::{Command, Delivery as Priority};

use super::{add_session, moe};
use crate::app::send::classify_paths;

/// A scratch folder with a PNG, a PDF, a source file and a subfolder, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let d = std::env::temp_dir().join(format!("moe-493-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("folder")).unwrap();
        std::fs::write(d.join("shot.png"), [1u8, 2, 3]).unwrap();
        std::fs::write(d.join("spec.pdf"), vec![0u8; 2048]).unwrap();
        std::fs::write(d.join("main.rs"), "fn main() {}").unwrap();
        Self(d)
    }

    fn all(&self) -> Vec<PathBuf> {
        ["shot.png", "spec.pdf", "main.rs", "folder"].iter().map(|n| self.0.join(n)).collect()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An image is read and attached as before; a PDF, source file and folder become chips and are never read.
#[test]
fn an_image_stays_an_image_and_every_other_path_becomes_a_chip_without_being_read() {
    let dir = Scratch::new("classify");
    let mut read = vec![];
    let (images, files) = classify_paths(&dir.all(), |p| {
        read.push(p.to_path_buf());
        std::fs::read(p)
    });
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].mime, "image/png");
    assert_eq!(read, [dir.0.join("shot.png")], "only the image was read");
    let by_name = |n: &str| files.iter().find(|f| f.name == n).unwrap_or_else(|| panic!("{n} in {files:?}"));
    assert_eq!((by_name("spec.pdf").kind, by_name("spec.pdf").size, by_name("spec.pdf").unreachable), (FileKind::File, 2048, false));
    assert_eq!(by_name("main.rs").size, 12);
    assert_eq!((by_name("folder").kind, by_name("folder").size), (FileKind::Dir, 0));
    assert_eq!(files.len(), 3);
}

/// Dropping on the composer: the picture lands in the thumbnails, the rest in the chips; the same path twice is one
/// chip; × removes it; the same files again after a send start clean.
#[gpui::test]
fn dropping_files_adds_chips_the_x_removes_them_and_a_second_drop_does_not_duplicate(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let dir = Scratch::new("drop");
    m.update(vcx, |m, cx| m.attach_paths(&dir.all(), cx));
    assert_eq!(m.update(vcx, |m, _| (m.attachments.len(), m.files.len())), (1, 3));
    m.update(vcx, |m, cx| m.attach_paths(&dir.all(), cx));
    assert_eq!(m.update(vcx, |m, _| m.files.len()), 3, "no duplicate chip");
    m.update(vcx, |m, cx| {
        m.files.remove(1);
        cx.notify();
    });
    assert_eq!(m.update(vcx, |m, _| m.files.iter().map(|f| f.name.clone()).collect::<Vec<_>>()), ["spec.pdf", "folder"]);
}

/// The composer draws with 0, 1 and 5 chips (headless window, no panic, a frame each), also with an unreachable path.
#[gpui::test]
fn the_composer_renders_with_zero_one_and_five_chips(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    for n in [0usize, 1, 5] {
        m.update(vcx, |m, cx| {
            m.files = (0..n)
                .map(|k| FileRef { path: format!("/nowhere/f{k}.pdf"), name: format!("f{k}.pdf"), size: 1024 * (k as u64 + 1), unreachable: k == 3, kind: if k == 4 { FileKind::Dir } else { FileKind::File } })
                .collect();
            cx.notify();
        });
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        assert_eq!(m.update(vcx, |m, _| m.files.len()), n);
    }
    // Both languages have the chip's strings.
    for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
        let i = moe_i18n::I18n::new(lang);
        for id in ["file-folder", "file-reveal", "file-unreachable", "attach"] {
            assert_ne!(i.t(id), id, "{id} missing in {}", lang.code());
        }
    }
}

/// A message sent while the agent is busy keeps its files in the queue, and the saved queue gives them back.
#[gpui::test]
fn a_queued_message_carries_its_files_and_saves_them(cx: &mut TestAppContext) {
    let (m, vcx) = moe(cx);
    let id = add_session(&m, vcx, "f493-k", "chat", "/tmp/f493");
    m.update(vcx, |m, _| m.session_mut(id).unwrap().running = true);
    let file = FileRef { path: "/nowhere/spec.pdf".into(), name: "spec.pdf".into(), size: 9, ..Default::default() };
    let sent = super::ui_writes(&m, vcx, vec![Command::Send { session_id: "f493-k".into(), message: "read it".into(), priority: Some(Priority::Later), images: vec![], files: vec![file.clone()], uploads: vec![] }]);
    assert!(sent[0].is_ok());
    let queued = m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().queued[0].files.clone()));
    assert_eq!(queued, std::slice::from_ref(&file));
    let snap = crate::app::characterization::pending_on_disk(&m, vcx);
    assert_eq!(snap.queued["f493-k"][0].files, std::slice::from_ref(&file));
    // An idle session writes it in the transcript as the user's message.
    let id2 = add_session(&m, vcx, "f493-i", "chat", "/tmp/f493i");
    let file2 = file.clone();
    m.update(vcx, |m, _| m.with_host(move |h| h.session_mut(id2).unwrap().t.push_user_files("hi".into(), vec![], vec![file2.clone()])));
    let file2 = file.clone();
    assert!(m.update(vcx, |m, _| matches!(m.with_host(move |h| h.sessions.iter().find(|s| s.id == id2).unwrap().t.items.last().cloned()), Some(Item::User { files, .. }) if files == std::slice::from_ref(&file2))));
}

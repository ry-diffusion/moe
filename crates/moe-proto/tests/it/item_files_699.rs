//! Card #699: the files item crosses the wire (JSON and `MessagePack`) and an item kind this build lacks reads as `Item::Unknown` inside a known event
//! instead of turning the event into an error, so an old client keeps its index and ignores what it cannot draw.

use moe_core::{FileKind, FileRef, Item};
use moe_proto::{Envelope, Event};

fn files() -> Item {
    Item::Files { caption: "ready".into(), files: vec![FileRef { path: "/w/model.3mf".into(), name: "model.3mf".into(), size: 4096, kind: FileKind::File, unreachable: false }] }
}

#[test]
fn the_files_item_round_trips_in_an_event_as_json_and_messagepack() {
    let ev = Event::ItemAppended { session_id: "k".into(), index: 7, item: files() };
    assert_eq!(Event::decode(&serde_json::to_string(&ev).unwrap()).unwrap(), ev);
    let bytes = rmp_serde::to_vec_named(&ev).unwrap();
    assert_eq!(rmp_serde::from_slice::<Event>(&bytes).unwrap(), ev);
}

#[test]
fn an_unknown_item_kind_is_unknown_in_json_and_messagepack_and_in_an_update() {
    for kind in ["item_appended", "item_updated"] {
        let v = serde_json::json!({"type": kind, "data": {"session_id": "k", "index": 3, "item": {"Hologram": {"depth": 3, "files": [1, 2]}}}});
        let want = |item| match kind {
            "item_appended" => Event::ItemAppended { session_id: "k".into(), index: 3, item },
            _ => Event::ItemUpdated { session_id: "k".into(), index: 3, item },
        };
        assert_eq!(Event::decode(&v.to_string()).unwrap(), want(Item::Unknown), "json {kind}");
        let bytes = rmp_serde::to_vec_named(&v).unwrap();
        assert_eq!(rmp_serde::from_slice::<Event>(&bytes).unwrap(), want(Item::Unknown), "messagepack {kind}");
    }
    // Unknown itself goes out and comes back.
    let ev = Event::ItemAppended { session_id: "k".into(), index: 0, item: Item::Unknown };
    assert_eq!(rmp_serde::from_slice::<Event>(&rmp_serde::to_vec_named(&ev).unwrap()).unwrap(), ev);
    let _ = std::any::type_name::<Envelope>();
}

/// MOE-1306: a View crosses the wire with its pictures named by hash; a build without the kind reads it as [`Item::Unknown`], as above.
#[test]
fn a_view_item_crosses_the_wire_with_its_pictures_named_by_hash() {
    let picture = moe_core::Img::new("image/png", b"px".to_vec());
    let step = moe_core::ViewStep { label: "open".into(), picture: Some(picture.clone()), ok: Some(false), ..moe_core::ViewStep::default() };
    let item = Item::View { title: "Login".into(), by: "Codex".into(), at: 3, steps: vec![step] };
    let ev = Event::ItemAppended { session_id: "k".into(), index: 1, item };
    let sent = serde_json::to_string(&ev).unwrap();
    assert!(sent.contains(picture.sha256()) && !sent.contains("data\":\""), "{sent}");
    assert_eq!(Event::decode(&sent).unwrap(), ev);
    assert_eq!(rmp_serde::from_slice::<Event>(&rmp_serde::to_vec_named(&ev).unwrap()).unwrap(), ev);
}

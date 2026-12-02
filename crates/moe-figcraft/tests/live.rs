//! Read-only check against a running `FigCraft`: `cargo test -p moe-figcraft -- --ignored --nocapture`.

use moe_figcraft::Source;

#[test]
#[ignore = "needs a running FigCraft with --control"]
fn reads_the_running_app() {
    let s = Source::detect(std::path::Path::new("/nonexistent")).unwrap();
    assert!(s.is_app());
    let docs = s.docs().unwrap();
    let doc = &docs.iter().find(|d| d.active).unwrap_or(&docs[0]).id;
    let o = s.outline(doc).unwrap();
    let f = o.pages.iter().flat_map(|p| &p.frames).next().unwrap();
    let png = s.render(doc, f.id, 0.1).unwrap();
    assert_eq!(&png[1..4], b"PNG");
    let comments = s.comments(doc).unwrap();
    let (cursor, _) = s.wait_events(None).unwrap();
    println!("docs {} pages {} frame {:?} png {}B comments {} cursor {cursor}", docs.len(), o.pages.len(), f.name, png.len(), comments.len());
}

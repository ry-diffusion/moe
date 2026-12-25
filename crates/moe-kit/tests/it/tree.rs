//! What a row of the sidebar gives up when it has no room.

use moe_kit::SIDEBAR_W;
use moe_kit::motion::Moves;
use moe_kit::tree::{Of, TreeRow, tree_row};
use rune::{AppSpec, Cx, El, Env, col, row, text};

fn view(_: &mut (), _: &mut Cx<()>) -> El {
    let k = &moe_kit::kit(false, Moves::default());
    let agent = TreeRow {
        model: Some("Sonnet 5".into()),
        reset: Some("02:45".into()),
        ago: Some("20m".into()),
        note: Some("parada há muito tempo".into()),
        ..TreeRow::new(Of::Agent("claude".into()), "Revisar".into())
    };
    let end = text("EXA-12").font(k.ty.small).nowrap();
    // The same words with all the room they want.
    let alone = text("Sonnet 5").font(k.ty.small).nowrap().key("alone");
    col()
        .w(SIDEBAR_W)
        .child(tree_row(k, "l", "a", &agent, None, None, Some(end)))
        .child(row().child(alone))
}

#[test]
fn the_model_of_an_agent_is_drawn_whole_and_its_state_gives_way() {
    let spec = AppSpec::without_init("tree", (400.0, 300.0), view).with_state(());
    let mut rt = spec.headless_runtime((400.0, 300.0), Env::new(false, 1.0));
    rt.frame(0.0);
    let widths = |words: &str| -> Vec<f32> {
        rt.elements()
            .iter()
            .filter(|e| e.text.as_deref() == Some(words))
            .map(|e| e.rect[2])
            .collect()
    };
    let model = widths("Sonnet 5");
    assert_eq!(model.len(), 2, "the row's and the one alone");
    assert_eq!(model[0], model[1], "the model is cut");
    let state = widths("parada há muito tempo")[0];
    assert!(state < 100.0, "the state gave no room: {state}");
}

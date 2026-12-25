//! The second line of a card's agent: what leaves it when it has no room.

use moe_kit::SIDEBAR_W;
use moe_kit::motion::Moves;
use moe_kit::tree::{Of, TreeRow, tree_row};
use rune::{AppSpec, Cx, El, Env, col, row, text};

/// The longest model and card code of the scenes, with each thing the second line may have to say.
const CASES: [(&str, Option<&str>, Option<&str>, bool); 5] = [
    ("quiet", None, None, false),
    ("limit", Some("02:45"), None, false),
    ("waits", None, Some("precisa de você"), false),
    ("failed", None, Some("falhou"), true),
    ("both", Some("02:45"), Some("precisa de você"), false),
];

const MODEL: &str = "Sonnet 5";
const CODE: &str = "EXA-12";

fn view(case: &usize, _: &mut Cx<usize>) -> El {
    let k = &moe_kit::kit(false, Moves::default());
    let (_, reset, calls, failed) = CASES[*case];
    let agent = TreeRow {
        model: Some(MODEL.into()),
        reset: reset.map(Into::into),
        calls: calls.map(Into::into),
        failed,
        ago: Some("20m".into()),
        ..TreeRow::new(Of::Agent("claude".into()), "Revisar".into())
    };
    let end = text(CODE).font(k.ty.small).nowrap();
    // The same words with all the room they want.
    let alone = [MODEL, CODE, "02:45", "precisa de você", "falhou", "20m"]
        .map(|words| row().child(text(words).font(k.ty.small).nowrap()));
    // The root takes the whole window: the sidebar is a column in it.
    let side = col()
        .w(SIDEBAR_W)
        .child(tree_row(k, "l", "a", &agent, None, None, vec![end]));
    col().child(side).children(alone)
}

#[test]
fn no_word_on_the_second_line_of_an_agent_is_cut() {
    for (case, (name, reset, calls, _)) in CASES.into_iter().enumerate() {
        let spec = AppSpec::without_init("tree", (400.0, 300.0), view).with_state(case);
        let mut rt = spec.headless_runtime((400.0, 300.0), Env::new(false, 1.0));
        rt.frame(0.0);
        // Left edge and width of each drawing of the words; the last one is the one alone.
        let drawn = |words: &str| -> Vec<(f32, f32)> {
            rt.elements()
                .iter()
                .filter(|e| e.text.as_deref() == Some(words))
                .map(|e| (e.rect[0], e.rect[2]))
                .collect()
        };
        let there = |words: &str| {
            let all = drawn(words);
            let Some(((x, w), (_, whole))) = (all.len() == 2).then(|| (all[0], all[1])) else {
                return false;
            };
            assert_eq!(w, whole, "{name}: {words} is cut");
            assert!(x + w <= SIDEBAR_W, "{name}: {words} leaves the sidebar");
            true
        };
        assert!(there(CODE) && there("20m"), "{name}");
        assert_eq!(there(MODEL), reset.is_none() && calls.is_none(), "{name}");
        assert_eq!(there("02:45"), reset.is_some() && calls.is_none(), "{name}");
        if let Some(words) = calls {
            assert!(there(words), "{name}");
        }
    }
}

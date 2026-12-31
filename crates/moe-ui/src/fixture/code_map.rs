//! The made-up map of the symbols of a shop, and who uses each.

use moe_core::blast_radius::{Touched, User};
use moe_proto::{
    CodeMap, CodeSymbol, ErrorCode, MapFailure, MapState, ProtoError, Reason, Reply, SymbolKind,
    SymbolUse, SymbolUses,
};

use super::PROJECTS;

/// How the map of each project is: there, not made, and not made because it failed.
pub(super) fn maps() -> Vec<(String, MapState)> {
    let states = [
        MapState::Ready { old: false },
        MapState::Off,
        MapState::Failed {
            why: MapFailure::Download,
        },
        MapState::Unavailable,
    ];
    PROJECTS.map(String::from).into_iter().zip(states).collect()
}

/// This many use the one that is used the most.
const MANY: u32 = 60;

fn symbols() -> Vec<CodeSymbol> {
    use SymbolKind::{Constant, Enum, Function, Method, Struct, Trait};
    let all = [
        ("Item", Struct, "src/loja/item.rs", 5, MANY + 1),
        ("Pedido", Struct, "src/loja/pedido.rs", 8, 6),
        ("Estado", Enum, "src/loja/pedido.rs", 22, 5),
        ("total", Function, "src/loja.rs", 2, 6),
        ("Pedido::fechar", Method, "src/loja/pedido.rs", 41, 3),
        ("vitrine", Function, "src/loja/vitrine.rs", 12, 2),
        ("Preco", Trait, "src/loja/item.rs", 30, 2),
        ("DESCONTO_MAXIMO", Constant, "src/loja.rs", 20, 1),
        ("com_frete", Function, "src/loja/entrega.rs", 3, 0),
        (
            "Vitrine::itens_que_estao_em_promocao_nesta_semana",
            Method,
            "src/loja/uma-pasta-comprida/com-um-nome-de-arquivo-que-nao-cabe.rs",
            1_204,
            0,
        ),
    ];
    let one = |(name, kind, path, line, users): (&str, _, &str, _, _)| CodeSymbol {
        id: name.into(),
        name: name.into(),
        kind,
        path: path.into(),
        line,
        users,
    };
    all.map(one).into()
}

pub(super) fn map(state: &MapState, query: &str, kind: Option<SymbolKind>) -> CodeMap {
    let mut map = CodeMap {
        state: state.clone(),
        symbols: vec![],
        more: false,
        kinds: vec![],
        rev: 0,
    };
    if !matches!(state, MapState::Ready { .. }) {
        return map;
    }
    let words = query.to_lowercase();
    let mut all = symbols();
    all.retain(|s| s.name.to_lowercase().contains(&words) || s.path.contains(&words));
    for one in &all {
        match map.kinds.iter_mut().find(|k| k.0 == one.kind) {
            Some((_, n)) => *n += 1,
            None => map.kinds.push((one.kind, 1)),
        }
    }
    map.kinds.sort_unstable();
    all.retain(|s| kind.is_none_or(|k| s.kind == k));
    map.symbols = all;
    map
}

/// `again`: the files changed since, and the last one that used it does not any more.
pub(super) fn symbol(id: &str, again: bool) -> Result<Reply, ProtoError> {
    let all = symbols();
    let named = |name: &str| all.iter().find(|s| s.name == name).cloned();
    let Some(symbol) = named(id) else {
        let gone = "refused by the made-up Host";
        return Err(ProtoError::because(
            ErrorCode::NotFound,
            Reason::SymbolGone,
            gone,
        ));
    };
    let other = |name: &str, kind, path: &str, line| SymbolUse {
        symbol: CodeSymbol {
            id: format!("{path}:{name}"),
            name: name.into(),
            kind,
            path: path.into(),
            line,
            users: 1,
        },
        line: line + 3,
        maybe: false,
        test: false,
    };
    let known = |name: &str, line| SymbolUse {
        symbol: named(name).expect("it is in the map"),
        line,
        maybe: false,
        test: false,
    };
    let mut its = SymbolUses {
        symbol,
        signature: None,
        about: None,
        used_by: vec![],
        uses: vec![],
        more: false,
    };
    match id {
        "total" => {
            its.signature = Some("(itens: &[Item]) -> u64".into());
            its.about = Some("Soma o que está no pedido, sem o frete.".into());
            let test = |name, line| SymbolUse {
                test: true,
                ..other(name, SymbolKind::Function, "tests/loja.rs", line)
            };
            its.used_by = vec![
                known("Pedido::fechar", 47),
                known("vitrine", 31),
                other("main", SymbolKind::Function, "src/main.rs", 14),
                other("relatorio.rs", SymbolKind::File, "src/bin/relatorio.rs", 6),
                SymbolUse {
                    maybe: true,
                    ..other(
                        "Relatorio::linha",
                        SymbolKind::Method,
                        "src/bin/relatorio.rs",
                        52,
                    )
                },
                test("soma_dois_itens", 9),
                test("um_pedido_vazio_soma_zero", 21),
            ];
            its.uses = vec![known("Item", 2), known("Preco", 3)];
        }
        "Item" => {
            let one = |n| {
                let path = match n {
                    1..=9 => "src/bin/relatorio.rs",
                    10..=14 => "src/loja.rs",
                    15..=31 => "src/loja/carrinho.rs",
                    32..=50 => "src/loja/vitrine.rs",
                    _ => "tests/loja.rs",
                };
                SymbolUse {
                    test: path.starts_with("tests"),
                    ..other(&format!("lista_{n}"), SymbolKind::Function, path, n)
                }
            };
            its.used_by = (1..=MANY).map(one).collect();
            let top = other("loja.rs", SymbolKind::File, "src/loja.rs", 1);
            its.used_by.insert(9, top);
            let same = other("Nota::item", SymbolKind::Method, "src/nota.rs", 12);
            its.used_by.push(SymbolUse {
                maybe: true,
                ..same
            });
        }
        _ => {}
    }
    if again {
        its.used_by.pop();
    }
    Ok(its.into())
}

/// The names that were changed in the window of the shop, with who uses them.
pub(super) fn touched() -> Vec<Touched> {
    let user = |name: &str, path: &str, line, maybe, test| User {
        name: name.into(),
        path: path.into(),
        line,
        maybe,
        test,
    };
    let of = |name: &str, users, more| Touched {
        id: name.into(),
        name: name.into(),
        users,
        more,
    };
    let sure = [
        ("Pedido::fechar", "src/loja/pedido.rs", 47),
        ("main", "src/main.rs", 17),
        ("src/bin/relatorio.rs", "src/bin/relatorio.rs", 9),
        ("Relatorio::linha", "src/bin/relatorio.rs", 55),
        ("Carrinho::somar", "src/loja/carrinho.rs", 88),
        ("Carrinho::remover", "src/loja/carrinho.rs", 120),
    ];
    let sure = sure.map(|(name, path, line)| user(name, path, line, false, false));
    let mut users = Vec::from(sure);
    users.push(user("linha", "src/loja/nota.rs", 12, true, false));
    users.push(user("soma_dois_itens", "tests/loja.rs", 12, false, true));
    vec![
        of("total", users, 0),
        of("com_frete", vec![], 0),
        of("DESCONTO_MAXIMO", vec![], 0),
    ]
}

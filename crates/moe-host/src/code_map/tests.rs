use super::*;

/// The tables of the index of Codegraph 1.6.7, as far as Moe reads them, with a small project.
fn written(at: &Path) {
    let db = rusqlite::Connection::open(at).unwrap();
    db.execute_batch(
        r#"CREATE TABLE nodes (id TEXT PRIMARY KEY, kind TEXT, name TEXT, qualified_name TEXT, file_path TEXT, start_line INTEGER, end_line INTEGER, signature TEXT, docstring TEXT);
        CREATE TABLE edges (source TEXT, target TEXT, kind TEXT, metadata TEXT, line INTEGER);
        CREATE TABLE unresolved_refs (from_node_id TEXT, reference_name TEXT, line INTEGER, status TEXT);
        CREATE TABLE project_metadata (key TEXT, value TEXT);
        INSERT INTO project_metadata VALUES ('index_state', 'complete');
        INSERT INTO nodes VALUES
            ('f:shop', 'file', 'shop.rs', 'src/shop.rs', 'src/shop.rs', 1, 40, NULL, NULL),
            ('f:main', 'file', 'main.rs', 'src/main.rs', 'src/main.rs', 1, 20, NULL, NULL),
            ('price', 'function', 'price', 'price', 'src/shop.rs', 3, 6, '(cart: &Cart) -> u64', '  What the cart costs. '),
            ('cart', 'struct', 'Cart', 'Cart', 'src/shop.rs', 8, 10, NULL, NULL),
            ('lane', 'enum', 'Lane', 'Lane', 'src/shop.rs', 12, 15, NULL, NULL),
            ('lane.open', 'enum_member', 'Open', 'Lane::Open', 'src/shop.rs', 13, 13, NULL, NULL),
            ('cart.pay', 'method', 'pay', 'Cart::pay', 'src/shop.rs', 17, 20, NULL, NULL),
            ('cart.close', 'method', 'close', 'Cart::close', 'src/shop.rs', 22, 24, NULL, NULL),
            ('prices_add_up', 'function', 'prices_add_up', 'prices_add_up', 'src/shop.rs', 30, 34, NULL, NULL),
            ('main', 'function', 'main', 'main', 'src/main.rs', 5, 9, NULL, NULL),
            ('TAX', 'variable', 'TAX', 'TAX', 'src/main.rs', 3, 3, NULL, NULL);
        INSERT INTO edges VALUES
            ('f:shop', 'price', 'contains', NULL, NULL), ('f:shop', 'lane', 'contains', NULL, NULL), ('lane', 'lane.open', 'contains', NULL, NULL),
            ('main', 'price', 'calls', '{"resolvedBy":"import","confidence":0.9,"refName":"price"}', 7),
            ('main', 'price', 'calls', '{"resolvedBy":"import","confidence":0.9,"refName":"price"}', 6),
            ('f:main', 'price', 'imports', '{"resolvedBy":"import","confidence":0.9}', 1),
            ('f:main', 'cart', 'imports', '{"resolvedBy":"import","confidence":0.9}', 2),
            ('prices_add_up', 'price', 'calls', '{"resolvedBy":"exact-match","confidence":0.9,"refName":"price"}', 32),
            ('main', 'cart.close', 'calls', '{"resolvedBy":"exact-match","confidence":0.7,"refName":"file.close"}', 8),
            ('cart.pay', 'price', 'calls', '{"resolvedBy":"exact-match","confidence":0.9,"refName":"price"}', 18),
            ('main', 'lane.open', 'references', NULL, 8),
            ('price', 'price', 'calls', NULL, 5);
        INSERT INTO unresolved_refs VALUES ('cart.pay', 'self.close', 19, 'failed'), ('cart.pay', 'self.gone', 19, 'failed'), ('main', 'self.close', 8, 'failed');"#,
    )
    .unwrap();
}

/// A project with those two files in git, and what answers for Codegraph: it writes the index above.
fn project(name: &str) -> (moe_tmp::TempPath, PathBuf) {
    let tmp = moe_tmp::TempPath::dir(name);
    let dir = tmp.join("loja");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("src/shop.rs"), format!("{}#[cfg(test)]\nmod tests {{\n{}}}\n", "// shop\n".repeat(26), "    // test\n".repeat(11))).unwrap();
    fs::write(dir.join("src/main.rs"), "// main\n".repeat(20)).unwrap();
    for args in [&["init", "-q"][..], &["config", "user.email", "a@b.c"], &["config", "user.name", "a"], &["add", "."], &["commit", "-qm", "a"]] {
        git_out(&dir, args);
    }
    written(&tmp.join("made.db"));
    (tmp, dir)
}

#[cfg(unix)]
fn write_program(says: &str) {
    fs::create_dir_all(program().parent().unwrap()).unwrap();
    fs::write(program(), format!("#!/bin/sh\n{says}\n")).unwrap();
    fs::set_permissions(program(), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
fn settled(dir: &Path) -> CodeMap {
    for _ in 0..400 {
        let now = read(dir, "", None);
        if !matches!(now.state, MapState::Getting { .. } | MapState::Reading | MapState::Ready { old: true }) {
            return now;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("it never ends");
}

#[test]
fn who_uses_what_and_how_sure_it_is() {
    let tmp = moe_tmp::TempPath::dir("moe-code-map-graph");
    fs::create_dir_all(tmp.join("src")).unwrap();
    fs::write(tmp.join("src/shop.rs"), format!("{}#[cfg(test)]\nmod tests {{\n", "\n".repeat(26))).unwrap();
    written(&tmp.join("a.db"));
    assert!(graph::whole(&tmp.join("a.db")) && !graph::whole(&tmp.join("b.db")));
    let graph = Graph::read(&tmp.join("a.db")).unwrap();
    let tests = Tests::of(&tmp);
    let of = |id: &str| {
        let all = graph.uses_of(&format!("src/shop.rs#{id}"), &tests).unwrap();
        let ends = |all: &[moe_proto::SymbolUse]| all.iter().map(|u| (u.symbol.name.clone(), u.line, u.maybe, u.test)).collect::<Vec<_>>();
        (ends(&all.used_by), ends(&all.uses))
    };
    let s = |name: &str, line, maybe, test| (name.to_string(), line, maybe, test);
    // Once each, where it is first used; who only brings it in is there already; the test comes last, and what calls itself is not there.
    assert_eq!(of("price").0, [s("main", 6, false, false), s("Cart::pay", 18, false, false), s("prices_add_up", 32, false, true)]);
    // A file that brings it in and does no more with it that anybody sees.
    assert_eq!(of("Cart").0, [s("src/main.rs", 2, false, false)]);
    // `self.close()` of the same type is for sure, `file.close()` has only the name, and `self` of nothing is nothing.
    assert_eq!(of("Cart::close").0, [s("Cart::pay", 19, false, false), s("main", 8, true, false)]);
    // A name of an enum counts for the enum.
    assert_eq!(of("Lane").0, [s("main", 8, false, false)]);
    assert_eq!(of("Cart::pay").1, [s("price", 18, false, false), s("Cart::close", 19, false, false)]);
    assert!(graph.uses_of("src/main.rs#src/main.rs", &tests).is_none() && graph.uses_of("src/shop.rs#Lane::Open", &tests).is_none());
    // Every line, and not the first of each: also where it calls itself and where it is brought in.
    let places = |id: &str| graph.places_of(&format!("src/shop.rs#{id}")).unwrap();
    assert_eq!(places("price"), (6, vec![("src/main.rs", 1, false), ("src/main.rs", 6, false), ("src/main.rs", 7, false), ("src/shop.rs", 5, false), ("src/shop.rs", 18, false), ("src/shop.rs", 32, false)]));
    assert_eq!(places("Cart::close").1, [("src/main.rs", 8, true), ("src/shop.rs", 19, false)]);
    assert_eq!(places("Lane").1, [("src/main.rs", 8, true)], "the line has the name of one of it, and maybe not its own");
    let price = graph.uses_of("src/shop.rs#price", &tests).unwrap();
    assert_eq!((price.signature.as_deref(), price.about.as_deref(), price.symbol.users), (Some("(cart: &Cart) -> u64"), Some("What the cart costs."), 3));

    let names = |query: &str, kind| {
        let (all, more, kinds) = graph.find(query, kind);
        assert!(!more);
        (all.into_iter().map(|s| s.name).collect::<Vec<_>>(), kinds)
    };
    let (all, kinds) = names("", None);
    assert_eq!((all[0].as_str(), all.len()), ("price", 8), "what is used the most is first, and no file is there");
    assert_eq!(kinds, [(SymbolKind::Function, 3), (SymbolKind::Method, 2), (SymbolKind::Struct, 1), (SymbolKind::Enum, 1), (SymbolKind::Constant, 1)]);
    assert_eq!(serde_json::to_string(&SymbolKind::Constant).unwrap(), "\"value\"", "what goes out has the name it had");
    assert_eq!(names(" PRICE ", None).0, ["price", "prices_add_up"]);
    assert_eq!(names("cart", Some(SymbolKind::Method)), (vec!["Cart::close".into(), "Cart::pay".into()], vec![(SymbolKind::Method, 2), (SymbolKind::Struct, 1)]));
    assert_eq!(names("main.rs tax", None).0, ["TAX"], "a word may be of the file");
    assert!(names("nada", None).0.is_empty());
}

/// All in one test: the program is one for the whole process.
#[cfg(unix)]
#[test]
fn a_map_is_made_read_again_and_thrown_away() {
    let (tmp, dir) = project("moe-code-map");
    let other = PathBuf::from("/nowhere");
    assert_eq!(read(&dir, "", None).state, MapState::Off);
    assert!(symbol(&dir, "price").is_none() && touched(&dir, "", None).is_none());

    // It stops in the middle: that is said, nothing is left, and asking again is a new try.
    write_program("mkdir -p $CODEGRAPH_DIR; echo x > $CODEGRAPH_DIR/codegraph.db; exit 3");
    start(&dir).unwrap();
    assert_eq!(settled(&dir).state, MapState::Failed { why: MapFailure::Reading });
    assert!(!dir.join(FOLDER).exists());

    let made = tmp.join("made.db");
    let calls = tmp.join("calls");
    write_program(&format!("echo \"$*|$CODEGRAPH_TELEMETRY|$DO_NOT_TRACK|$CODEGRAPH_NO_DAEMON|$CARGO_MANIFEST_DIR\" >> {0}\ncase $1 in init) mkdir -p $CODEGRAPH_DIR; echo '*' > $CODEGRAPH_DIR/.gitignore; cp {1} $CODEGRAPH_DIR/codegraph.db;; esac", calls.display(), made.display()));
    start(&dir).unwrap();
    let map = settled(&dir);
    assert_eq!((map.state, map.symbols.len()), (MapState::Ready { old: false }, 8));
    let first = map.rev;
    let ran = || fs::read_to_string(&calls).unwrap();
    assert_eq!(ran(), "init --yes --local-only|0|1|1|\nsync -q|0|1|1|\n", "and none of this process's own environment goes with it");
    start(&dir).unwrap();
    read(&dir, "price", None);
    assert_eq!(ran().lines().count(), 2, "it is there, and nothing changed");

    // A change of `price`, by the lines it has now, and `main`, which changes too, is no news.
    let text = fs::read_to_string(dir.join("src/shop.rs")).unwrap();
    fs::write(dir.join("src/shop.rs"), text.replacen("// shop\n// shop\n// shop\n// shop\n", "// shop\n// shop\n// shop\n// loja\n", 1)).unwrap();
    std::thread::sleep(LOOKED);
    let diff = git_out(&dir, &["diff", "HEAD"]);
    let users = |t: &Touched| t.users.iter().map(|u| (u.name.clone(), u.path.clone(), u.test)).collect::<Vec<_>>();
    let all = touched(&dir, &diff, None).unwrap();
    let price = &all["src/shop.rs"];
    assert_eq!((price.len(), price[0].name.as_str()), (1, "price"));
    assert_eq!(users(&price[0]), [("main".into(), "src/main.rs".into(), false), ("Cart::pay".into(), "src/shop.rs".into(), false), ("prices_add_up".into(), "src/shop.rs".into(), true)]);
    assert_eq!(ran().lines().count(), 3, "it was read again");
    assert_eq!(read(&dir, "", None).rev, first + 1, "and who looks at it is told");

    // What an agent gets.
    let ask = |args: Value| serde_json::from_str::<Value>(&answer(&dir, &args, false).unwrap()).unwrap();
    let price = &ask(json!({"query": "price", "uses": true}))["symbols"];
    assert_eq!((price[0]["at"].as_str(), price[0]["users"].as_u64(), price[1]["used_by"].is_null()), (Some("src/shop.rs:3"), Some(3), true), "{price}");
    assert_eq!(price[0]["used_by"][2], json!({"name": "prices_add_up", "at": "src/shop.rs:32", "test": true}));
    let places = &ask(json!({"query": "price", "places": true}))["symbols"];
    assert_eq!((places[0]["end"].as_u64(), places[0]["places"].as_array().map(Vec::len), places[1]["places"].is_null()), (Some(6), Some(6), true), "{places}");
    let pay = ask(json!({"query": "pay", "uses": true, "kind": "method", "limit": 1}));
    assert_eq!((pay["symbols"][0]["name"].as_str(), pay["symbols"][0]["uses"][1]["at"].as_str()), (Some("Cart::pay"), Some("src/shop.rs:22")));
    assert!(answer(&dir, &json!({"query": " "}), false).is_err() && answer(&dir, &json!({"query": "a", "kind": "nada"}), false).is_err());
    // From another checkout: the file is not the same here, so what counts is the name git gives.
    let head = git_out(&dir, &["rev-parse", "HEAD"]);
    let far = "diff --git a/src/shop.rs b/src/shop.rs\n--- a/src/shop.rs\n+++ b/src/shop.rs\n@@ -90,2 +90,2 @@ impl Cart { fn pay(&self) {\n-    a\n+    b\n     c\n";
    assert_eq!(touched(&dir, far, Some(head.trim())).unwrap()["src/shop.rs"][0].name, "Cart::pay");
    assert!(touched(&dir, far, Some("0000000000000000000000000000000000000000")).is_none(), "a revision of another repository");

    // What changed takes long to read (72 s with the computer busy, on 2026-12-31): the map from before is given, and says so.
    let go = tmp.join("go");
    write_program(&format!("echo \"$*\" >> {}; while [ ! -e {} ]; do sleep 0.02; done", calls.display(), go.display()));
    let (runs, was) = (ran().lines().count(), read(&dir, "", None).rev);
    fs::write(dir.join("src/new.rs"), "// new\n").unwrap();
    std::thread::sleep(LOOKED);
    let started = Instant::now();
    for _ in 0..3 {
        let late = ask(json!({"query": "price", "uses": true}));
        assert_eq!((late["symbols"][0]["users"].as_u64(), late["note"].as_str().is_some_and(|n| n.contains("brought up to date"))), (Some(3), true), "{late}");
    }
    assert!(started.elapsed() < PATIENCE * 5, "it is waited for once, not by each: {:?}", started.elapsed());
    assert_eq!((ran().lines().count(), read(&dir, "", None).state), (runs + 1, MapState::Ready { old: true }), "one at a time");
    fs::write(&go, "").unwrap();
    let now = settled(&dir);
    assert_eq!((now.state, now.rev), (MapState::Ready { old: false }, was + 1));
    assert!(ask(json!({"query": "price"}))["note"].is_null());

    // Thrown away while it is read again: that stops, and what it wrote does not come back.
    fs::remove_file(&go).unwrap();
    fs::write(dir.join("src/new.rs"), "// newer\n").unwrap();
    std::thread::sleep(LOOKED);
    assert_eq!(read(&dir, "", None).state, MapState::Ready { old: true });
    remove(&dir, &[dir.clone(), other]).unwrap();
    assert!(!index(&dir).exists() && !root().exists() && dir.join("src/main.rs").is_file());
    assert_eq!(read(&dir, "", None).state, MapState::Off);
    // The person threw it away: it does not come back by itself, and git does not see the mark of that.
    want(&dir);
    assert_eq!(read(&dir, "", None).state, MapState::Off);
    assert!(answer(&dir, &json!({"query": "price"}), false).unwrap_err().contains("threw it away"));
    assert!(!git_out(&dir, &["status", "--porcelain"]).contains(FOLDER));

    // Taken back while it reads: it stops, and leaves nothing.
    write_program("mkdir -p $CODEGRAPH_DIR; exec sleep 60");
    let started = Instant::now();
    start(&dir).unwrap();
    while !matches!(read(&dir, "", None).state, MapState::Reading) || dir.join(FOLDER).join(OFF).exists() {
        std::thread::sleep(POLL / 10);
    }
    assert_eq!(read(&dir, "", None).state, MapState::Reading);
    remove(&dir, &[]).unwrap();
    assert!(started.elapsed() < Duration::from_secs(20) && !index(&dir).exists() && !root().exists());
    assert_eq!(read(&dir, "", None).state, MapState::Off);

    // One nobody asked for is made when somebody looks for a symbol, but only in a repository.
    fs::remove_dir_all(dir.join(FOLDER)).unwrap();
    write_program(&format!("mkdir -p $CODEGRAPH_DIR; cp {} $CODEGRAPH_DIR/codegraph.db", made.display()));
    assert_eq!(ask(json!({"query": "TAX"}))["symbols"][0]["at"], "src/main.rs:3");
    let bare = tmp.join("solta");
    fs::create_dir_all(&bare).unwrap();
    want(&bare);
    assert_eq!(read(&bare, "", None).state, MapState::Off);
    remove(&dir, &[]).unwrap();
}

/// Downloads 60 MB: by hand, with `--run-ignored only`, when the version changes.
#[ignore = "it downloads the real program"]
#[test]
fn the_real_program_makes_a_map() {
    let (_tmp, dir) = project("moe-code-map-real");
    fs::write(dir.join("src/shop.rs"), "pub struct Cart;\nimpl Cart {\n    pub fn pay(&self) -> u64 { self.close(); price(self) }\n    fn close(&self) {}\n}\npub fn price(_: &Cart) -> u64 { 1 }\n").unwrap();
    fs::write(dir.join("src/main.rs"), "mod shop;\nuse shop::Cart;\nfn main() {\n    println!(\"{}\", Cart.pay());\n}\n").unwrap();
    start(&dir).unwrap();
    let began = Instant::now();
    while matches!(read(&dir, "", None).state, MapState::Getting { .. } | MapState::Reading) && began.elapsed() < Duration::from_secs(300) {
        std::thread::sleep(POLL);
    }
    let map = read(&dir, "price", None);
    assert_eq!(map.state, MapState::Ready { old: false });
    let users: Vec<_> = symbol(&dir, &map.symbols[0].id).unwrap().used_by.into_iter().map(|u| (u.symbol.name, u.maybe)).collect();
    assert_eq!(users, [("Cart::pay".to_string(), false)]);
    assert!(git_out(&dir, &["status", "--porcelain"]).lines().all(|l| l.ends_with(".rs")), "its folder is not in git");
    remove(&dir, &[]).unwrap();
}

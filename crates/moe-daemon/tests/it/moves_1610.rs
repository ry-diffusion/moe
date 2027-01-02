//! MOE-1610: a computer with no window has its switch of the moves in the command line.

use moe_daemon::cli;
use moe_db::Db;
use moe_host::moving::SETTING;

#[test]
fn the_switch_of_the_moves_is_put_and_said_with_no_window() {
    let dir = moe_tmp::TempPath::new("moe-moves-1610", "");
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("moe.db")).unwrap();
    let says = |on| {
        let mut out = Vec::new();
        cli::moves(&db, on, &mut out).unwrap();
        String::from_utf8(out).unwrap()
    };
    assert!(says(None).contains("do not move"), "off from the factory");
    assert_eq!(db.setting(SETTING).unwrap(), None, "to ask changes nothing");
    assert!(says(Some(true)).contains("may move"));
    assert_eq!(db.setting(SETTING).unwrap().as_deref(), Some("1"), "what the Host reads");
    assert!(says(None).contains("may move"));
    assert!(says(Some(false)).contains("do not move"));
    assert_eq!(db.setting(SETTING).unwrap().as_deref(), Some("0"));
}

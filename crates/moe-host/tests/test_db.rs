//! Integration tests build moe-host without cfg(test). The self dev-dependency turns `test-support` on, so the store is
//! in memory and the data dir is a temp dir: a `cargo test -p moe-host` never writes to the user's moe.db.

#[test]
fn integration_tests_never_use_the_users_data_dir() {
    let dir = moe_host::settings::data_dir();
    assert!(
        dir.starts_with(std::env::temp_dir()),
        "integration tests must use a temp data dir, got {}",
        dir.display()
    );
    assert_ne!(
        dir,
        moe_db::data_dir(),
        "integration tests must not open the user's moe.db"
    );
}

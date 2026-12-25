//! What the transcripts cost in memory at launch (MOE-1215). `launch_memory` builds its own database of made-up sessions; it never opens the user's.

use super::*;

/// The shape of the sample: loaded sessions, items in each, and one picture every so many items.
const SESSIONS: usize = 60;
const ITEMS: usize = 1000;
const PICTURE_EVERY: usize = 100;
/// Set for the child process that writes the sample, so what it allocates is not in the numbers.
const WRITE_TO: &str = "MOE_TEST_MEMORY_DB";

/// Words that zstd cannot fold into nothing, `n` bytes of them.
fn prose(seed: usize, n: usize) -> String {
    let mut x = seed as u64 + 1;
    let mut s = String::with_capacity(n + 20);
    while s.len() < n {
        x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        s.push_str(["session", "crate::store", "transcript", "the", "of", "writes", "self.items", "->", "\n", "0x"][(x >> 40) as usize % 10]);
        s.push_str(&format!("{} ", (x >> 50) & 0xff));
    }
    s
}

/// A conversation as agents write them: of ten items, one prompt, one answer, one thought, one turn end and six tools with their output.
fn conversation(session: usize) -> Transcript {
    let mut t = Transcript::default();
    for i in 0..ITEMS {
        let seed = session * ITEMS + i;
        match i % 10 {
            0 => {
                let pics = if i % PICTURE_EVERY == 0 { vec![moe_core::Img::new("image/png", seed.to_le_bytes().repeat(27_500))] } else { vec![] };
                t.push_user(prose(seed, 600), pics);
            }
            1 => t.items.push(moe_core::Item::Thought { text: prose(seed, 800), at: 1, ms: 1 }),
            8 => t.items.push(moe_core::Item::Agent { text: prose(seed, 1500), images: vec![] }),
            9 => t.items.push(moe_core::Item::TurnEnd { secs: 1, stop: "end_turn".into() }),
            _ => t.apply(&serde_json::json!({"update": {
                "sessionUpdate": "tool_call", "toolCallId": format!("t{seed}"), "title": "Read file", "kind": "execute", "status": "completed",
                "rawInput": {"command": prose(seed, 200)}, "content": [{"type": "content", "content": {"type": "text", "text": prose(seed, 3000)}}],
            }})),
        }
    }
    t
}

fn write_sample(path: &std::path::Path) {
    let mut db = Db::open(path).unwrap();
    db.set_setting("chunks_backup", "test").unwrap();
    for n in 0..SESSIONS {
        let mut s = Session::new(n as u64 + 1, AgentKind::Claude, PathBuf::from("/tmp/proj-a"), Level::default());
        s.key = format!("memory-{n}");
        s.t = conversation(n);
        write_save(&mut db, &mut Written::new(), true, &mut row_fields(&s, None), &mut s.t).unwrap();
    }
}

/// (bytes the process holds allocated, bytes it takes from the machine), in MB.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn now() -> (f64, f64) {
    let mut st = std::mem::MaybeUninit::<libc::malloc_statistics_t>::zeroed();
    // SAFETY: a null zone asks for the sum of all zones, and `st` is the struct the call fills.
    let live = unsafe {
        libc::malloc_zone_statistics(std::ptr::null_mut(), st.as_mut_ptr());
        st.assume_init().size_in_use
    };
    (live as f64 / 1e6, crate::resources::phys_footprint(std::process::id()).unwrap_or(0) as f64 / 1e6)
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[allow(unsafe_code)]
fn now() -> (f64, f64) {
    // SAFETY: takes nothing and returns a plain struct.
    let m = unsafe { libc::mallinfo2() };
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let kb: f64 = status.lines().find_map(|l| l.strip_prefix("RssAnon:")).and_then(|v| v.split_whitespace().next()).unwrap().parse().unwrap();
    ((m.uordblks + m.hblkhd) as f64 / 1e6, kb * 1024.0 / 1e6)
}

/// `cargo nextest run -p moe-host --run-ignored only --no-capture -E 'test(launch_memory)'`
#[test]
#[cfg(any(target_os = "macos", all(target_os = "linux", target_env = "gnu")))]
#[ignore = "a measurement: writes a sample of about 300 MB and prints what each part takes"]
fn launch_memory() {
    if let Some(path) = std::env::var_os(WRITE_TO) {
        write_sample(std::path::Path::new(&path));
        return;
    }
    let dir = moe_tmp::TempPath::dir("moe-store-memory");
    let path = dir.path().join("moe.db");
    let name = std::thread::current().name().unwrap().to_string();
    let wrote = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", &name, "--ignored"]).env(WRITE_TO, &path).status().unwrap();
    assert!(wrote.success());

    let mut last = now();
    let mut step = |what: &str| {
        let n = now();
        println!("{what:<44} live {:>7.0} MB ({:>+6.0})   taken {:>7.0} MB ({:>+6.0})", n.0, n.0 - last.0, n.1, n.1 - last.1);
        last = n;
        n
    };
    println!("size of an item: {} bytes", std::mem::size_of::<moe_core::Item>());
    let db = Db::open(&path).unwrap();
    let mut next = 0;
    let mut sessions: Vec<Session> = db.session_rows().unwrap().into_iter().filter_map(|r| session_from_row(r, &mut || { next += 1; next })).map(|(s, _)| s).collect();
    let keys: Vec<String> = sessions.iter().map(|s| s.key.clone()).collect();
    let json: usize = db.transcript_parts(&keys[..1]).unwrap().iter().flat_map(|p| &p.2).map(String::len).sum();
    println!("{} sessions of {ITEMS} items, about {} MB of JSON", keys.len(), json * keys.len() / 1_000_000);
    step("rows only");
    let loaded = load_transcripts(&db, &keys).unwrap();
    let (read, _) = step("transcripts read");
    for l in loaded {
        let s = sessions.iter_mut().find(|s| s.key == l.key).unwrap();
        assert!(s.apply_transcript(l.t));
        seed_loaded(&s.key, &s.t, l.seed.expect("the sample loads as it was saved"));
    }
    let (live, taken) = step("+ what was saved (SENT)");
    assert!(live < read * 1.05, "what was saved is held twice");
    assert!(taken < live * 1.3, "the load leaves its working memory behind: {taken:.0} MB taken for {live:.0} MB in use");
    SENT.lock().unwrap().clear();
    step("- SENT");
    for s in &mut sessions {
        for i in &mut s.t.items {
            if let moe_core::Item::User { images, .. } = i {
                images.clear();
            }
        }
    }
    step("- pictures");
    sessions.clear();
    step("- transcripts");
}

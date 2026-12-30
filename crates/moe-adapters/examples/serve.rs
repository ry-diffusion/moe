//! The adapter alone, for a trial by hand: ACP on stdin and stdout.

fn main() {
    if let Err(e) = moe_adapters::serve("claude") {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

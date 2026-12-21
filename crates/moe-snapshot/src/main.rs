//! `moe-snapshot --screen settings/engines --theme dark --size 1400x900 [--scale 2] [--out file.png]`: draws one scene of Moe offscreen
//! with fictitious data and prints the PNG's path (card #816). No window is shown, no focus taken, no screen captured.

use color_eyre::eyre::{WrapErr as _, eyre};

fn main() -> color_eyre::Result<()> {
    color_eyre::install()?;
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_env("MOE_SNAPSHOT_LOG")).with_writer(std::io::stderr).init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("moe-snapshot --screen <chat|sidebar|board|image|tasks|settings/<page>> [--theme light|dark] [--size 1400x900] [--scale 1|2] [--tab code|chat] [--out file.png]");
        println!("screens: {}", moe_snapshot::scene::Screen::all().iter().map(ToString::to_string).collect::<Vec<_>>().join(", "));
        return Ok(());
    }
    let (spec, out) = moe_snapshot::scene::Spec::from_args(args).map_err(|e| eyre!(e))?;
    let path = moe_snapshot::render::write(&spec, out.as_deref().map(std::path::Path::new)).wrap_err("drawing the scene")?;
    println!("{}", path.display());
    Ok(())
}

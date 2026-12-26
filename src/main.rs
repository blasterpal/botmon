mod context;
mod dashboard;
mod display;
mod gpu;
mod labels;
mod mac;
mod model;
mod store;
use anyhow::{Result, bail};
use std::{
    io::Write,
    path::PathBuf,
    time::{Duration, Instant},
};
use store::Store;
const CREDITS: &str = "Built by Hank Beaver and Codex.";
const NAME: &str = env!("CARGO_PKG_NAME");
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let cmd = args.next().unwrap_or_else(|| "view".into());
    if args.next().is_some() {
        bail!("Usage: {NAME} [view|collect|--no-context]")
    }
    match cmd.as_str() {
        "-h" | "--help" => {
            println!(
                "{NAME} • local agent resource monitor for macOS\n\n  {NAME} collect   Save readings every 10 seconds\n  {NAME} --no-context   Start with live labels hidden\n  {NAME}           Open the dashboard (? for help, q to quit)\n\n{CREDITS}"
            );
            return Ok(());
        }
        "-V" | "--version" => {
            println!("{NAME} {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        "collect" | "view" | "--no-context" => {}
        _ => bail!("Usage: {NAME} [view|collect|--no-context]"),
    }
    let home = std::env::home_dir()
        .ok_or_else(|| anyhow::anyhow!("No home directory"))?
        .join(PathBuf::from("Library/Application Support/agent-top"));
    store::prepare(&home)?;
    if cmd != "collect" {
        return dashboard::run(&Store::open(&home)?, cmd == "--no-context");
    }
    let _lock = store::lock(&home)?;
    let mut db = Store::open(&home)?;
    db.tiers()?;
    let mut sampler = mac::Sampler::new()?;
    let interval = Duration::from_secs(model::STEP as u64);
    println!(
        "{NAME}   •   local history every {}s   •   Ctrl-C stops collection",
        model::STEP
    );
    let mut errors = 0;
    loop {
        let start = Instant::now();
        match sampler.sample().and_then(|s| {
            db.append(&s)?;
            Ok(s.rows.len())
        }) {
            Ok(n) => print!("\r{n:4} processes   saved    errors {errors}   "),
            Err(e) => {
                errors += 1;
                eprintln!("Sample failed ({errors}): {e}")
            }
        }
        std::io::stdout().flush()?;
        std::thread::sleep(
            interval
                .saturating_sub(start.elapsed())
                .max(Duration::from_millis(100)),
        );
    }
}

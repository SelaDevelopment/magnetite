use std::time::Instant;

/// The mimalloc allocator for every heap allocation of the server.
#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> anyhow::Result<()> {
    let ended = run();
    // Log lines are written by their own thread.
    magnetite::flush_logs();
    if magnetite::crashed() {
        std::process::exit(1);
    }
    ended
}

fn run() -> anyhow::Result<()> {
    let since = Instant::now();
    let args = magnetite::Args::parse(std::env::args().skip(1));
    magnetite::init_server_logging(&args.server_dir());
    let config = magnetite::Config::load_all(&args)?;
    // The server runs only once the operator agreed to the Minecraft EULA.
    if !magnetite::eula_agreed(&config.server_dir) {
        return Ok(());
    }
    let (max_tick, dir) = (config.max_tick_time, config.server_dir.clone());
    let (look, install) = (config.update_check, config.auto_update);
    let handle = magnetite::start(config)?;
    magnetite::log_ready(handle.addr, since);
    magnetite::start_watchdog(&handle, max_tick, &dir);
    magnetite::console(&handle);
    magnetite::look_for_updates(&handle, look, install);
    handle.wait();
    magnetite::restart_if_asked(&dir);
    Ok(())
}

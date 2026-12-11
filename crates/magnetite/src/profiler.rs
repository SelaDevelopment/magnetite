// Feeds tick timings to the debug and perf profilers and finishes perf recordings.

use crate::game::Game;
use magnetite_command::lang::{render, text, tr};
use magnetite_command::profile::{Recording, TickSample, perf_stopped, save_perf};
use magnetite_protocol::packets::play::SystemChat;
use magnetite_text::{Component, NamedColor};

impl Game {
    /// Adds one finished tick to running profiles, costing nothing while none runs.
    pub(crate) fn profile_tick(&mut self, nanos: u64) {
        if !self.world.cmd.profiler.active() {
            return;
        }
        let phases = self.timings.phases.map(|ms| (f64::from(ms) * 1.0e6) as u64);
        let sample = TickSample {
            tick: self.tick,
            nanos,
            phases,
        };
        if let Some(r) = self.world.cmd.profiler.tick(sample) {
            self.finish_perf(&r);
        }
    }

    // Tells the source the recording stopped, then saves the zip report like vanilla.
    fn finish_perf(&mut self, r: &Recording) {
        self.perf_message(r.source, perf_stopped(r));
        let system = self.system_report();
        let msg = match save_perf(&self.config.server_dir, &self.config.level_name, &system, r) {
            Ok(name) => tr("commands.perf.reportSaved", vec![text(name)]),
            Err(e) => {
                tracing::error!("Failed to save the debug report: {e}");
                tr("commands.perf.reportFailed", vec![]).color(NamedColor::Red)
            }
        };
        self.perf_message(r.source, msg);
    }

    // Success feedback to a player who may have left, or to the console.
    fn perf_message(&self, source: Option<i32>, msg: Component) {
        let feedback = self
            .world
            .cmd
            .rules
            .bool(magnetite_command::rules::id::SEND_COMMAND_FEEDBACK);
        match source {
            Some(id) => {
                if let (true, Some(v)) = (feedback, self.views.get(&id)) {
                    v.link.send(&SystemChat {
                        message: msg,
                        overlay: false,
                    });
                }
            }
            None => tracing::info!("{}", render(&msg)),
        }
    }

    // The system.txt of the perf report.
    fn system_report(&self) -> String {
        let v = magnetite_data::version::VERSION_NAME;
        let cpus = std::thread::available_parallelism().map_or(1, |n| n.get());
        [
            format!("Minecraft Version: {v}"),
            format!("Minecraft Version ID: {v}"),
            format!(
                "Operating System: {} ({})",
                std::env::consts::OS,
                std::env::consts::ARCH
            ),
            format!("Server Brand: magnetite {}", env!("CARGO_PKG_VERSION")),
            format!("CPUs: {cpus}"),
            format!("Tile Workers: {}", self.lattice.threads()),
            format!(
                "Player Count: {} / {}",
                self.views.len(),
                self.config.max_players
            ),
            format!("Loaded Chunks: {}", self.chunks.len()),
            format!("Entities: {}", self.entities.len()),
            format!("Data Packs: {}", self.world.cmd.library.packs.len()),
        ]
        .join("\n")
            + "\n"
    }
}

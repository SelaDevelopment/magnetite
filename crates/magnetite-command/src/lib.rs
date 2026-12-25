/// Advancement definitions and player progress.
pub mod advancement;
/// The advancement command.
pub mod advancement_cmd;
/// Argument values such as positions and game modes.
pub mod args;
/// Reading of command arguments.
pub mod argument;
/// World border.
pub mod border;
/// Boss bars.
pub mod bossbar;
/// The bossbar command.
pub mod bossbar_cmd;
/// Clock timelines and time markers.
pub mod clock;
/// The clone command.
pub mod clone;
/// Brigadier style completion of command lines.
pub mod complete;
/// The compute command.
pub mod compute;
/// Conditions and predicates.
pub mod cond;
/// Data command targets.
pub mod data;
/// The data command.
pub mod data_cmd;
/// Data pack loading.
pub mod datapack;
/// The datapack command.
pub mod datapack_cmd;
/// The dialog command.
pub mod dialog;
/// Command execution and suggestions.
pub mod dispatch;
/// The enchant command.
pub mod enchant;
/// The environmentattribute command.
pub mod environmentattribute;
/// Plugin events of commands and server settings.
pub mod events;
/// The command executor.
pub mod exec;
/// The fetchprofile command.
pub mod fetchprofile;
/// The fillbiome command.
pub mod fillbiome;
/// The forceload command.
pub mod forceload;
/// Data pack functions.
pub mod function;
/// The gamerule command.
pub mod gamerule;
/// The item command and item parsing.
pub mod item_cmd;
/// Item predicate arguments.
pub mod item_pred;
/// Item commands such as give and clear.
pub mod items;
/// English messages and console rendering.
pub mod lang;
/// Operators, whitelist and bans.
pub mod lists;
/// The locate command.
pub mod locate;
/// The loot command.
pub mod loot;
/// Nbt paths.
pub mod nbtpath;
/// Number providers of the compute command.
pub mod numbers;
/// Packets waiting to be sent.
pub mod outbox;
/// The particle command and its option parsing.
pub mod particle;
/// The place command.
pub mod place;
/// The playsound command.
pub mod playsound;
/// The posteffect command.
pub mod posteffect;
/// Tick profiler reports of the debug and perf commands.
pub mod profile;
/// Suggestion providers and registry lists.
pub mod providers;
/// Command line cursor.
pub mod reader;
/// The reload command.
pub mod reload;
/// Score, selector and NBT parts of texts.
pub mod resolve;
/// The ride command.
pub mod ride;
/// The rotate command.
pub mod rotate;
/// Game rules.
pub mod rules;
/// The schedule command.
pub mod schedule;
/// Scoreboard and teams.
pub mod score;
/// The scoreboard command.
pub mod scoreboard;
/// Entity selectors and command sources.
pub mod selector;
/// Named random sequences.
pub mod sequences;
/// What commands need from the game.
pub mod server;
/// Slot source arguments.
pub mod slots;
/// Snbt parsing and printing.
pub mod snbt;
mod snbt_grammar;
/// The spectate command.
pub mod spectate;
/// The spreadplayers command.
pub mod spreadplayers;
/// World command state.
pub mod state;
/// The stopsound command.
pub mod stopsound;
/// The stopwatch command.
pub mod stopwatch;
/// The effect, experience, damage and attribute commands.
pub mod survival;
/// The swing command.
pub mod swing;
/// The tag command.
pub mod tag;
/// The team command.
pub mod team;
/// The teammsg command.
pub mod teammsg;
/// The tick command.
pub mod tick;
/// Tick rate state.
pub mod tickrate;
/// The tps report.
pub mod tps;
/// Command trees in packet form.
pub mod tree;
/// The trigger command.
pub mod trigger;
/// Newer builds of this server.
pub mod updates;
/// The name to UUID cache of usercache.json.
pub mod usercache;
/// Shared helpers.
pub mod util;
/// Vanilla command implementations.
pub mod vanilla;
/// Matching command lines against trees.
pub mod walk;
/// The waypoint command.
pub mod waypoint;
/// The worldborder command.
pub mod worldborder;

pub use args::GameMode;
pub use dispatch::{Dispatcher, Gate, RootCommand, RootSet, Suggestions};
pub use lists::Lists;
pub use selector::{Source, Target};
pub use server::{
    Difficulty, JavaMemory, ListsGuard, MemoryReport, ModeChange, Server, SlotHolder, SpawnPlace,
    TitleKind, TpsReport, Weather, WeatherData, WorldState,
};
pub use state::CommandState;
pub use survival::SurvivalOp;
pub use tree::Tree;

/// The version of this server with the number of a published build.
pub fn server_version() -> String {
    version_of(option_env!("MAGNETITE_BUILD"))
}

fn version_of(build: Option<&str>) -> String {
    match build {
        Some(number) if !number.is_empty() => {
            format!("{}-build.{number}", magnetite_data::version::VERSION_NAME)
        }
        _ => env!("CARGO_PKG_VERSION").to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::version_of;

    #[test]
    fn published_builds_show_their_number() {
        assert!(version_of(Some("12")).ends_with("-build.12"));
        assert_eq!(version_of(Some("")), env!("CARGO_PKG_VERSION"));
        assert_eq!(version_of(None), env!("CARGO_PKG_VERSION"));
    }
}

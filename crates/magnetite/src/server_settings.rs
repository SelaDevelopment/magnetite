// Settings of the running server that plugins read and change.

use crate::dimension::OVERWORLD;
use crate::game::Game;
use crate::host::GameHost;
use crate::survival::Spot;
use crate::world_access;
use magnetite_command::server::changed;
use magnetite_command::{GameMode, SpawnPlace};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_protocol::packets::play::SetDefaultSpawnPosition;
use magnetite_protocol::types::{BlockPos, GlobalPos};
use magnetite_text::Component;

/// Settings the game itself applies.
pub(crate) mod setting {
    pub const SPAWN_PROTECTION: i32 = 4;
    pub const IDLE_TIMEOUT: i32 = 5;
    pub const PAUSE_SECONDS: i32 = 6;
    pub const GAME_MODE: i32 = 7;
    pub const AUTOSAVE: i32 = 8;
    pub const SAVE_PLAYERS: i32 = 9;
    pub const KEEP_AWAKE: i32 = 10;
    pub const RESPAWN_WORLD: i32 = 11;
}

/// What plugins read about the running server.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Running {
    paused: bool,
    protection: i32,
    idle: i32,
    pause_seconds: i32,
    mode: i32,
    pub autosave: bool,
    respawn: i32,
}

impl Running {
    // Shows a write that waits for the main window.
    fn note(&mut self, setting: i32, value: i32) {
        match setting {
            setting::SPAWN_PROTECTION => self.protection = value,
            setting::IDLE_TIMEOUT => self.idle = value,
            setting::PAUSE_SECONDS => self.pause_seconds = value,
            setting::GAME_MODE => self.mode = value,
            setting::AUTOSAVE => self.autosave = value != 0,
            setting::RESPAWN_WORLD => self.respawn = value,
            _ => {}
        }
    }
}

impl GameHost {
    /// Writes a setting the game applies.
    pub(crate) fn set_running(&self, setting: i32, value: i32) -> Result<(), i32> {
        let valid = match setting {
            setting::GAME_MODE => mode_of(value).is_some(),
            setting::RESPAWN_WORLD => u8::try_from(value).is_ok(),
            _ => (setting::SPAWN_PROTECTION..=setting::RESPAWN_WORLD).contains(&setting),
        };
        if !valid {
            return Err(-1);
        }
        if world_access::game_mut(|g| g.apply_setting(setting, value)).is_none() {
            self.server_ops.lock().queue_setting(setting, value);
        }
        Ok(())
    }

    /// Writes the state of the running server.
    pub(crate) fn write_running(&self, w: &mut WireWriter) {
        let live = world_access::game(Game::running);
        let now = self.server_ops.lock().running(live, Running::note);
        let flag = i32::from;
        w.int(flag(now.paused))
            .int(now.protection)
            .int(now.idle)
            .int(now.pause_seconds)
            .int(now.mode)
            .int(flag(now.autosave))
            .int(now.respawn);
        let motd = self.net.get().map(|net| net.live.motd().0);
        w.str(&motd.map(|m| m.to_json().to_string()).unwrap_or_default());
    }

    /// True when the automatic save covers a world.
    pub(crate) fn autosaves(&self, dim: u8) -> bool {
        let live = world_access::game(Game::running);
        let on = self.server_ops.lock().running(live, Running::note).autosave;
        on && !self.ops.lock().level.unsaved.contains(&dim)
    }

    /// Takes one world into the automatic save or out of it.
    pub(crate) fn set_autosave(&self, dim: u8, on: bool) -> Result<(), i32> {
        let off_everywhere = {
            let live = world_access::game(Game::running);
            !self.server_ops.lock().running(live, Running::note).autosave
        };
        let worlds: Vec<u8> = self.world_list.read().iter().map(|w| w.id).collect();
        {
            let unsaved = &mut self.ops.lock().level.unsaved;
            if !on {
                unsaved.insert(dim);
                return Ok(());
            }
            if off_everywhere {
                unsaved.extend(worlds);
            }
            unsaved.remove(&dim);
        }
        if off_everywhere {
            self.set_running(setting::AUTOSAVE, 1)?;
        }
        Ok(())
    }

    /// Changes the message of the server list.
    pub(crate) fn set_server_motd(&self, r: &mut WireReader<'_>) -> Result<(), i32> {
        let component = r.int().ok_or(-1)? != 0;
        let text = r.str().ok_or(-1)?;
        let net = self.net.get().ok_or(-2)?;
        if component {
            net.live.show_motd(Component::from_json_str(text));
            return Ok(());
        }
        net.live.set_motd(text);
        let raw = text.to_owned();
        if world_access::game_mut(|g| g.keep_motd(raw.clone())).is_none() {
            self.server_ops.lock().queue_motd(raw);
        }
        Ok(())
    }
}

fn mode_of(id: i32) -> Option<GameMode> {
    GameMode::from_id(u8::try_from(id).ok()?)
}

impl Game {
    /// The state plugins read.
    pub(crate) fn running(&self) -> Running {
        let limit = self.config.pause_when_empty_seconds.saturating_mul(20);
        let empty = self.admin.empty_ticks;
        Running {
            paused: empty > 0 && empty >= limit,
            protection: self.config.spawn_protection,
            idle: self.world.idle_timeout,
            pause_seconds: self.config.pause_when_empty_seconds,
            mode: i32::from(self.world.default_game_mode.id()),
            autosave: self.world.autosave,
            respawn: i32::from(self.worlds.respawn),
        }
    }

    /// Applies one setting a plugin wrote.
    pub(crate) fn apply_setting(&mut self, setting: i32, value: i32) {
        match setting {
            setting::SPAWN_PROTECTION => {
                self.config.spawn_protection = value;
                self.persist("spawn-protection", &value.to_string());
            }
            setting::IDLE_TIMEOUT => {
                self.world.idle_timeout = value;
                self.config.player_idle_timeout = value;
                self.persist("player-idle-timeout", &value.to_string());
            }
            setting::PAUSE_SECONDS => {
                self.config.pause_when_empty_seconds = value;
                self.persist("pause-when-empty-seconds", &value.to_string());
            }
            setting::GAME_MODE => {
                if let Some(mode) = mode_of(value) {
                    self.world.default_game_mode = mode;
                }
            }
            setting::AUTOSAVE => self.world.autosave = value != 0,
            setting::SAVE_PLAYERS => {
                let ids: Vec<i32> = self.views.keys().copied().collect();
                for id in ids {
                    self.save_player(id);
                }
            }
            setting::KEEP_AWAKE => self.admin.keep_awake = value != 0,
            setting::RESPAWN_WORLD => {
                if let Some(dim) = u8::try_from(value).ok()
                    && self.worlds.contains(dim)
                {
                    self.move_respawn(dim);
                }
            }
            _ => {}
        }
    }

    /// True when the automatic save covers the active world.
    pub(crate) fn autosaves_here(&self) -> bool {
        let dim = self.dims.active;
        self.world.autosave && !self.host.ops.lock().level.unsaved.contains(&dim)
    }

    /// Keeps the message of the server list for the next start.
    pub(crate) fn keep_motd(&mut self, raw: String) {
        self.persist("motd", &raw);
        self.config.motd = raw;
    }

    // Makes the spawn of a world the common respawn point.
    fn move_respawn(&mut self, dim: u8) {
        self.world.respawn = None;
        if dim != OVERWORLD && self.ensure_spawn(dim) {
            let own = self.worlds.get(dim).and_then(|d| d.spawn);
            self.world.respawn = own.map(|(pos, yaw)| SpawnPlace {
                dim: crate::dimension::name(dim).to_owned(),
                pos,
                rot: [yaw, 0.0],
            });
        }
        self.world.changed |= changed::SPAWN;
        self.worlds.respawn = dim;
    }

    /// Brings the list of worlds in step with the common respawn point.
    pub(crate) fn follow_respawn(&mut self) {
        self.worlds.follow(self.world.respawn.as_ref());
    }

    /// Points compasses at the common respawn point.
    pub(crate) fn spawn_packet(&self) -> SetDefaultSpawnPosition {
        let (dim, [x, y, z], [yaw, pitch]) = match &self.world.respawn {
            Some(r) => (r.dim.as_str(), r.pos, r.rot),
            None => (
                crate::dimension::name(OVERWORLD),
                self.world.spawn,
                self.world.spawn_rot,
            ),
        };
        SetDefaultSpawnPosition {
            pos: GlobalPos {
                dimension: dim.into(),
                pos: BlockPos { x, y, z },
            },
            yaw,
            pitch,
        }
    }

    /// Where players without an own respawn point appear.
    pub(crate) fn common_spot(&mut self) -> (u8, Spot) {
        let dim = self.worlds.respawn;
        if dim != crate::dimension::OVERWORLD && self.ensure_spawn(dim) {
            let own = self.worlds.get(dim).and_then(|d| d.spawn);
            let spot =
                own.and_then(|(pos, yaw)| self.with_dim(dim, |g| g.spot_around(pos, [yaw, 0.0])));
            if let Some(spot) = spot {
                return (dim, spot);
            }
        }
        let spot = self.with_dim(crate::dimension::OVERWORLD, Game::world_spot);
        let spot = spot.unwrap_or(Spot {
            pos: [0.5, 80.0, 0.5],
            yaw: 0.0,
            pitch: 0.0,
        });
        (crate::dimension::OVERWORLD, spot)
    }
}

#[cfg(test)]
#[path = "server_settings_tests.rs"]
mod tests;

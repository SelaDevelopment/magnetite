#![doc = "Survival helpers for the headless bot, health, effects, falling and respawn."]

use crate::{Bot, raw};
use anyhow::Result;
use magnetite_data::packets::play;
use magnetite_protocol::packets::play::{
    ClientCommand, ClientCommandKind, MovePlayer, PlayerCombatKill, Respawn, SetExperience,
    SetHealth, UpdateAttributes, UpdateMobEffect,
};
use magnetite_protocol::{Decode, Packet};
use std::collections::HashMap;
use std::time::Duration;

/// Survival facts the bot has seen, such as an attribute base value and its modifiers by id.
pub type Attribute = (f64, Vec<(String, f64, i32)>);

#[derive(Debug, Default, Clone)]
pub struct SurvivalSeen {
    /// Latest health.
    pub health: Option<f32>,
    /// Latest food level.
    pub food: Option<i32>,
    /// Latest saturation.
    pub saturation: Option<f32>,
    /// Every health value received, in order.
    pub health_log: Vec<f32>,
    /// Latest experience bar as progress, level and total.
    pub xp: Option<(f32, i32, i32)>,
    /// Active effects by registry id.
    pub effects: HashMap<i32, UpdateMobEffect>,
    /// Effects removed, in order.
    pub removed_effects: Vec<i32>,
    /// Death message plain text of the last death.
    pub death: Option<String>,
    /// Respawn packets received.
    pub respawns: u32,
    /// Attribute bases and modifier amounts by registry id.
    pub attributes: HashMap<i32, Attribute>,
}

impl SurvivalSeen {
    pub(crate) fn record(&mut self, id: i32, body: &[u8]) {
        let b = &mut &body[..];
        match id {
            play::clientbound::SET_HEALTH => {
                if let Ok(h) = SetHealth::decode(b) {
                    self.health = Some(h.health);
                    self.food = Some(h.food);
                    self.saturation = Some(h.saturation);
                    self.health_log.push(h.health);
                }
            }
            play::clientbound::SET_EXPERIENCE => {
                if let Ok(x) = SetExperience::decode(b) {
                    self.xp = Some((x.progress, x.level, x.total));
                }
            }
            play::clientbound::UPDATE_MOB_EFFECT => {
                if let Ok(x) = UpdateMobEffect::decode(b) {
                    self.effects.insert(x.effect, x);
                }
            }
            play::clientbound::REMOVE_MOB_EFFECT => {
                if let Ok(x) = magnetite_protocol::packets::play::RemoveMobEffect::decode(b) {
                    self.effects.remove(&x.effect);
                    self.removed_effects.push(x.effect);
                }
            }
            play::clientbound::PLAYER_COMBAT_KILL => {
                if let Ok(k) = PlayerCombatKill::decode(b) {
                    self.death = Some(magnetite_command::lang::render(&k.message));
                }
            }
            play::clientbound::RESPAWN => match Respawn::decode(b) {
                Ok(_) => self.respawns += 1,
                Err(e) => eprintln!("RESPAWN decode {e:?} len {}", body.len()),
            },
            play::clientbound::UPDATE_ATTRIBUTES => {
                if let Ok(u) = UpdateAttributes::decode(b) {
                    for a in u.attributes {
                        let mods = a
                            .modifiers
                            .iter()
                            .map(|m| (m.id.clone(), m.amount, m.operation as i32))
                            .collect();
                        self.attributes.insert(a.attribute, (a.base, mods));
                    }
                }
            }
            _ => {}
        }
    }
}

impl Bot {
    /// Sends one move with an explicit ground flag and polls for a tick.
    pub async fn move_to(&mut self, pos: [f64; 3], on_ground: bool) -> Result<()> {
        self.pos = pos;
        let m = MovePlayer {
            pos: Some(pos),
            rot: Some([self.yaw, self.pitch]),
            on_ground,
            horizontal_collision: false,
        };
        self.w.push_raw(&m.to_bytes());
        self.poll_for(Duration::from_millis(50)).await
    }

    /// Falls from the current height to a ground height like a client under gravity.
    pub async fn fall_to(&mut self, ground_y: f64) -> Result<()> {
        let mut vy = 0.0f64;
        let mut y = self.pos[1];
        while y > ground_y {
            vy = (vy - 0.08) * 0.98;
            y = (y + vy).max(ground_y);
            let pos = [self.pos[0], y, self.pos[2]];
            self.move_to(pos, y <= ground_y).await?;
        }
        // One more tick on the ground.
        let pos = self.pos;
        self.move_to(pos, true).await
    }

    /// Asks the server to respawn after dying.
    pub async fn respawn(&mut self) -> Result<()> {
        self.w.push_raw(
            &ClientCommand {
                action: ClientCommandKind::PerformRespawn,
            }
            .to_bytes(),
        );
        self.w.flush().await?;
        Ok(())
    }

    /// Starts or stops sprinting like the player command packet.
    pub async fn sprint(&mut self, on: bool) -> Result<()> {
        self.w
            .push_raw(&raw(play::serverbound::PLAYER_COMMAND, |v| {
                magnetite_protocol::write_varint(v, self.entity_id);
                magnetite_protocol::write_varint(v, if on { 1 } else { 2 });
                magnetite_protocol::write_varint(v, 0);
            }));
        self.w.flush().await?;
        Ok(())
    }

    /// Polls until a condition on the bot holds or the time runs out.
    pub async fn wait_until(
        &mut self,
        limit: Duration,
        mut done: impl FnMut(&Bot) -> bool,
    ) -> Result<bool> {
        let end = std::time::Instant::now() + limit;
        while std::time::Instant::now() < end {
            if done(self) {
                return Ok(true);
            }
            self.poll_for(Duration::from_millis(50)).await?;
        }
        Ok(done(self))
    }
}

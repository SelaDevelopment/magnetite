#![doc = "Scoreboard, world border, boss bar and tick state the bot has seen."]

use magnetite_data::packets::play;
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::{
    BossEvent, BossEventOp, InitializeBorder, ObjectiveMethod, SetBorderCenter, SetBorderLerpSize,
    SetBorderSize, SetDisplayObjective, SetObjective, SetPlayerTeam, SetScore, TeamMethod,
    TickingState,
};
use std::collections::{HashMap, HashSet};

/// Facts from commands that change shared state.
#[derive(Debug, Default, Clone)]
pub struct VanillaSeen {
    /// Objective names currently known.
    pub objectives: HashSet<String>,
    /// Objective shown in each display slot.
    pub display: HashMap<i32, String>,
    /// Score by owner and objective.
    pub scores: HashMap<(String, String), i32>,
    /// Latest border size.
    pub border_size: Option<f64>,
    /// Latest border target size.
    pub border_target: Option<f64>,
    /// Latest border center.
    pub border_center: Option<[f64; 2]>,
    /// Team names known.
    pub teams: HashSet<String>,
    /// Boss bar progress by id.
    pub bars: HashMap<uuid::Uuid, f32>,
    /// Latest tick rate and frozen flag.
    pub ticking: Option<(f32, bool)>,
}

impl VanillaSeen {
    pub(crate) fn record(&mut self, id: i32, body: &[u8]) {
        let b = &mut &body[..];
        match id {
            play::clientbound::SET_OBJECTIVE => {
                if let Ok(p) = SetObjective::decode(b) {
                    match p.method {
                        ObjectiveMethod::Remove => {
                            self.objectives.remove(&p.name);
                        }
                        _ => {
                            self.objectives.insert(p.name);
                        }
                    }
                }
            }
            play::clientbound::SET_DISPLAY_OBJECTIVE => {
                if let Ok(p) = SetDisplayObjective::decode(b) {
                    self.display.insert(p.slot, p.objective);
                }
            }
            play::clientbound::SET_SCORE => {
                if let Ok(p) = SetScore::decode(b) {
                    self.scores.insert((p.owner, p.objective), p.score);
                }
            }
            play::clientbound::SET_PLAYER_TEAM => {
                if let Ok(p) = SetPlayerTeam::decode(b) {
                    match p.method {
                        TeamMethod::Remove => {
                            self.teams.remove(&p.name);
                        }
                        TeamMethod::Add(..) => {
                            self.teams.insert(p.name);
                        }
                        _ => {}
                    }
                }
            }
            play::clientbound::INITIALIZE_BORDER => {
                if let Ok(p) = InitializeBorder::decode(b) {
                    self.border_size = Some(p.old_size);
                    self.border_target = Some(p.new_size);
                    self.border_center = Some([p.center_x, p.center_z]);
                }
            }
            play::clientbound::SET_BORDER_SIZE => {
                if let Ok(p) = SetBorderSize::decode(b) {
                    self.border_size = Some(p.size);
                    self.border_target = Some(p.size);
                }
            }
            play::clientbound::SET_BORDER_LERP_SIZE => {
                if let Ok(p) = SetBorderLerpSize::decode(b) {
                    self.border_size = Some(p.old_size);
                    self.border_target = Some(p.new_size);
                }
            }
            play::clientbound::SET_BORDER_CENTER => {
                if let Ok(p) = SetBorderCenter::decode(b) {
                    self.border_center = Some([p.x, p.z]);
                }
            }
            play::clientbound::BOSS_EVENT => {
                if let Ok(p) = BossEvent::decode(b) {
                    match p.op {
                        BossEventOp::Add { progress, .. } => {
                            self.bars.insert(p.id, progress);
                        }
                        BossEventOp::Remove => {
                            self.bars.remove(&p.id);
                        }
                        BossEventOp::UpdateProgress(v) => {
                            self.bars.insert(p.id, v);
                        }
                        _ => {}
                    }
                }
            }
            play::clientbound::TICKING_STATE => {
                if let Ok(p) = TickingState::decode(b) {
                    self.ticking = Some((p.tick_rate, p.frozen));
                }
            }
            _ => {}
        }
    }
}

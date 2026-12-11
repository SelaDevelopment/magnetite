// Statistics and saved data plugins read and change. Offline players need the main window.

use crate::game::Game;
use crate::host::GameHost;
use crate::stats::Kind;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, Tag};

/// Sub operations of the statistic host call.
pub(crate) mod sub {
    pub const GET: i32 = 0;
    pub const SET: i32 = 1;
}

/// Sub operations of the offline player host call.
pub(crate) mod offline {
    pub const PDC_GET: i32 = 0;
    pub const PDC_SET: i32 = 1;
    pub const SPOTS: i32 = 2;
}

/// A queued statistic write of an online player.
#[derive(Debug, Clone)]
pub(crate) struct StatWrite {
    id: i32,
    kind: Kind,
    value: i32,
    amount: i32,
    criteria: String,
}

fn text(r: &mut WireReader<'_>) -> Result<String, i32> {
    r.str().map(str::to_owned).ok_or(-1)
}

fn uuid_of(r: &mut WireReader<'_>) -> Result<uuid::Uuid, i32> {
    let hi = r.long().ok_or(-1)? as u64;
    let lo = r.long().ok_or(-1)? as u64;
    Ok(uuid::Uuid::from_u64_pair(hi, lo))
}

// The scoreboard criteria name of a stat, like Stat buildName.
fn criteria_of(kind: &str, value: &str) -> String {
    format!("{}:{}", kind.replace(':', "."), value.replace(':', "."))
}

impl GameHost {
    // The online player with a uuid.
    fn online_id(&self, uuid: uuid::Uuid) -> Option<i32> {
        self.players
            .read()
            .iter()
            .find(|(_, p)| p.link.uuid() == uuid)
            .map(|(id, _)| *id)
    }

    /// Handles the statistic host call. The target is a flag, then an entity id or uuid.
    pub(crate) fn plugin_stat(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let op = r.int().ok_or(-1)?;
        let (mut id, uuid) = match r.int().ok_or(-1)? {
            0 => (Some(r.int().ok_or(-1)?), None),
            _ => (None, Some(uuid_of(r)?)),
        };
        if let Some(u) = uuid {
            id = self.online_id(u);
        }
        let type_key = text(r)?;
        let value_key = text(r)?;
        let kind = crate::stats::kind_named(&type_key).ok_or(-1)?;
        let value = crate::stats::value_id(kind, &value_key).ok_or(-1)?;
        match op {
            sub::GET => {
                let v = match id {
                    Some(id) => {
                        let queued = self.player_ops.lock().stats.iter().rev().find_map(|s| {
                            (s.id == id && s.kind == kind && s.value == value).then_some(s.amount)
                        });
                        match queued {
                            Some(v) => v,
                            None => crate::world_access::game(|g| {
                                Some(g.ent(id)?.player()?.stats.get(kind, value))
                            })
                            .flatten()
                            .ok_or(-2)?,
                        }
                    }
                    None => {
                        let u = uuid.ok_or(-1)?;
                        crate::world_access::game(|g| {
                            crate::stats::load(&g.store.root, u).get(kind, value)
                        })
                        .ok_or(-2)?
                    }
                };
                w.int(v);
            }
            sub::SET => {
                let amount = r.int().ok_or(-1)?;
                if amount < 0 {
                    return Err(-1);
                }
                match id {
                    Some(id) => {
                        self.player_ops.lock().stats.push(StatWrite {
                            id,
                            kind,
                            value,
                            amount,
                            criteria: criteria_of(&type_key, &value_key),
                        });
                    }
                    None => {
                        let u = uuid.ok_or(-1)?;
                        crate::world_access::game(|g| {
                            let mut s = crate::stats::load(&g.store.root, u);
                            s.set(kind, value, amount);
                            crate::stats::save_offline(&g.store.root, u, &s);
                        })
                        .ok_or(-2)?;
                    }
                }
            }
            _ => return Err(-1),
        }
        Ok(())
    }

    /// Handles the offline player host call, saved data of a player by uuid.
    pub(crate) fn plugin_offline(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let op = r.int().ok_or(-1)?;
        let uuid = uuid_of(r)?;
        // An online player answers from what the server holds now.
        let online = self.online_id(uuid).is_some();
        match op {
            offline::PDC_GET => {
                if online {
                    let pdc = self.pdc.lock();
                    w.bytes(pdc.get(&uuid).map_or(&[][..], Vec::as_slice));
                    return Ok(());
                }
                let saved = crate::world_access::game(|g| g.store.read_player(uuid)).ok_or(-2)?;
                let mut bytes = Vec::new();
                if let Some(Tag::Compound(c)) = saved.as_ref().and_then(|t| t.get("BukkitValues")) {
                    magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(c.clone())));
                }
                w.bytes(&bytes);
            }
            offline::PDC_SET => {
                let bytes = r.bytes().ok_or(-1)?;
                let mut b = bytes;
                let Ok(Some(Tag::Compound(c))) = magnetite_nbt::read_network(&mut b) else {
                    return Err(-1);
                };
                if online {
                    self.pdc.lock().insert(uuid, bytes.to_vec());
                    return Ok(());
                }
                crate::world_access::game(|g| {
                    // Like Paper, an offline container only saves into an existing player file.
                    let Some(mut tag) = g.store.read_player(uuid) else {
                        return Err(-1);
                    };
                    if c.is_empty() {
                        tag.shift_remove("BukkitValues");
                    } else {
                        tag.insert("BukkitValues".into(), Tag::Compound(c));
                    }
                    g.store.write_player(uuid, tag);
                    Ok(())
                })
                .ok_or(-2)??;
            }
            offline::SPOTS => {
                // The saved respawn point and last death spot, for offline players.
                let saved = crate::world_access::game(|g| g.store.read_player(uuid)).ok_or(-2)?;
                let tag = saved.unwrap_or_default();
                write_spot(w, tag.get("respawn").and_then(Tag::as_compound), true);
                write_spot(
                    w,
                    tag.get("LastDeathLocation").and_then(Tag::as_compound),
                    false,
                );
            }
            _ => return Err(-1),
        }
        Ok(())
    }
}

// One saved spot as a flag, the dimension, the block and for respawn points the angle and force.
fn write_spot(w: &mut WireWriter, c: Option<&Compound>, respawn: bool) {
    let pos = c.and_then(|c| match c.get("pos") {
        Some(Tag::IntArray(v)) if v.len() == 3 => Some([v[0], v[1], v[2]]),
        _ => None,
    });
    let (Some(c), Some(pos)) = (c, pos) else {
        w.int(0);
        return;
    };
    let dim = c
        .get("dimension")
        .and_then(Tag::as_str)
        .unwrap_or("minecraft:overworld");
    w.int(1).str(dim).int(pos[0]).int(pos[1]).int(pos[2]);
    if respawn {
        let angle = match c.get("angle") {
            Some(Tag::Float(f)) => f64::from(*f),
            _ => 0.0,
        };
        w.double(angle);
        w.int(i32::from(c.get("forced").and_then(Tag::as_i64) == Some(1)));
    }
}

impl Game {
    /// Applies the statistic writes plugins queued, with the scoreboard criteria they feed.
    pub(crate) fn apply_stat_writes(&mut self) {
        let writes = std::mem::take(&mut self.host.player_ops.lock().stats);
        for s in writes {
            let Some(e) = self.entities.get_mut(s.id) else {
                continue;
            };
            let name = e.player().map(|p| p.link.profile.name.clone());
            if let Some(p) = e.player_mut() {
                p.stats.set(s.kind, s.value, s.amount);
            }
            // Like CraftStatistic setStatistic, objectives with the stat as criteria follow.
            if let Some(name) = name {
                self.world
                    .cmd
                    .scoreboard
                    .for_criteria(&s.criteria, &name, |_| s.amount);
            }
        }
    }
}

#![doc = "Maps, statistics and spectator camera the bot has seen, plus requests for them."]

use crate::Bot;
use anyhow::Result;
use magnetite_data::packets::play;
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::{
    AwardStats, ClientCommand, ClientCommandKind, MapItemData, SetCamera, SpectatorAction,
};
use std::collections::HashMap;
use std::time::Duration;

/// Contents of one map as the client holds it.
#[derive(Debug, Clone)]
pub struct MapSeen {
    /// Zoom level.
    pub scale: i8,
    /// Locked flag.
    pub locked: bool,
    /// Color ids, 128 by 128.
    pub colors: Vec<u8>,
    /// Marker types last sent.
    pub decorations: Vec<i32>,
}

/// Facts from map, stats and camera packets.
#[derive(Debug, Default, Clone)]
pub struct Observed {
    /// Maps by id.
    pub maps: HashMap<i32, MapSeen>,
    /// Stat values by stat type and value id.
    pub stats: HashMap<(i32, i32), i32>,
    /// Latest camera entity id.
    pub camera: Option<i32>,
    /// Sounds heard by registry name, in order.
    pub sounds: Vec<String>,
    /// Level events as type, block position and data, in order.
    pub level_events: Vec<(i32, [i32; 3], i32)>,
}

impl Observed {
    pub(crate) fn record(&mut self, id: i32, body: &[u8]) {
        let b = &mut &body[..];
        match id {
            play::clientbound::MAP_ITEM_DATA => {
                if let Ok(p) = MapItemData::decode(b) {
                    let m = self.maps.entry(p.map_id).or_insert_with(|| MapSeen {
                        scale: p.scale,
                        locked: p.locked,
                        colors: vec![0; 16384],
                        decorations: Vec::new(),
                    });
                    m.scale = p.scale;
                    m.locked = p.locked;
                    if let Some(d) = p.decorations {
                        m.decorations = d.iter().map(|d| d.kind).collect();
                    }
                    if let Some(c) = p.color_patch {
                        let (w, h) = (c.width as usize, c.height as usize);
                        for y in 0..h {
                            for x in 0..w {
                                let at = (c.start_x as usize + x) + (c.start_y as usize + y) * 128;
                                if at < 16384
                                    && let Some(v) = c.colors.0.get(x + y * w)
                                {
                                    m.colors[at] = *v;
                                }
                            }
                        }
                    }
                }
            }
            play::clientbound::AWARD_STATS => {
                if let Ok(p) = AwardStats::decode(b) {
                    for s in p.stats {
                        self.stats.insert((s.stat_type, s.value), s.amount);
                    }
                }
            }
            play::clientbound::SOUND => {
                if let Ok(p) = magnetite_protocol::packets::play::Sound::decode(b)
                    && let magnetite_protocol::types::Holder::Reference(id) = p.sound
                    && let Some(name) = magnetite_data::registries::SOUND_EVENT.name(id as u32)
                {
                    self.sounds.push(name.to_owned());
                }
            }
            play::clientbound::LEVEL_EVENT => {
                if let Ok(p) = magnetite_protocol::packets::play::LevelEvent::decode(b) {
                    self.level_events
                        .push((p.kind, [p.pos.x, p.pos.y, p.pos.z], p.data));
                }
            }
            play::clientbound::SET_CAMERA => {
                if let Ok(p) = SetCamera::decode(b) {
                    self.camera = Some(p.camera_id);
                }
            }
            _ => {}
        }
    }
}

impl Bot {
    /// Asks for the statistics like the stats screen and waits for the answer.
    pub async fn request_stats(&mut self) -> Result<()> {
        self.observed.stats.clear();
        self.send_packet(&ClientCommand {
            action: ClientCommandKind::RequestStats,
        })
        .await?;
        self.poll_for(Duration::from_millis(300)).await
    }

    /// Value of a custom stat the server sent, by name.
    pub fn custom_stat(&self, name: &str) -> i32 {
        let t = magnetite_data::registries::STAT_TYPE.id("minecraft:custom");
        let v = magnetite_data::registries::CUSTOM_STAT.id(name);
        match (t, v) {
            (Some(t), Some(v)) => self
                .observed
                .stats
                .get(&(t as i32, v as i32))
                .copied()
                .unwrap_or(0),
            _ => 0,
        }
    }

    /// Value of a mined stat for a block, by name.
    pub fn mined_stat(&self, block: &str) -> i32 {
        let t = magnetite_data::registries::STAT_TYPE.id("minecraft:mined");
        let v = magnetite_data::registries::BLOCK.id(block);
        match (t, v) {
            (Some(t), Some(v)) => self
                .observed
                .stats
                .get(&(t as i32, v as i32))
                .copied()
                .unwrap_or(0),
            _ => 0,
        }
    }

    /// Sends a spectator action that looks through an entity.
    pub async fn spectate(&mut self, entity: i32) -> Result<()> {
        self.send_packet(&SpectatorAction {
            entity_id: Some(entity),
        })
        .await
    }
}

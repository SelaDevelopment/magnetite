// Packets a plugin sends one client.

use crate::host::GameHost;
use magnetite_jvm::wire::WireReader;
use magnetite_protocol::packets::play::{
    BlockDestruction, BlockEntityData, ClearDialogPlay, ClockUpdate, ContainerSetSlot,
    CustomChatCompletions, DeleteChat, EntityEvent, GameEvent, HurtAnimation, MapColorPatch,
    MapDecoration, MapItemData, MessageSignature, OpenBook, OpenSignEditor, PackedSignature,
    PlayerInfoEntry, PlayerInfoUpdate, RemoveMobEffect, SetBorderCenter, SetBorderLerpSize,
    SetBorderSize, SetBorderWarningDelay, SetBorderWarningDistance, SetDefaultSpawnPosition,
    SetEquipment, SetExperience, SetHealth, SetTime, ShowDialogPlay, UpdateMobEffect, info_action,
};
use magnetite_protocol::types::{BlockPos, ByteArray, GlobalPos, Holder};
use magnetite_text::Component;

/// Sub operations of the client host call.
pub(crate) mod sub {
    pub const SIGN: i32 = 0;
    pub const BLOCK_DAMAGE: i32 = 1;
    pub const EQUIPMENT: i32 = 2;
    pub const ENTITY_EVENT: i32 = 3;
    pub const HURT: i32 = 4;
    pub const EXPERIENCE: i32 = 5;
    pub const HEALTH: i32 = 6;
    pub const EFFECT: i32 = 7;
    pub const EFFECT_REMOVE: i32 = 8;
    pub const GAME_EVENT: i32 = 9;
    pub const BLOCK_ENTITY: i32 = 10;
    pub const MAP: i32 = 11;
    pub const LISTED: i32 = 12;
    pub const COMPLETIONS: i32 = 13;
    pub const BOOK: i32 = 14;
    pub const SIGN_EDITOR: i32 = 15;
    pub const TIME: i32 = 16;
    pub const WEATHER: i32 = 17;
    pub const LEVEL_EVENT: i32 = 18;
    pub const DIALOG: i32 = 19;
    pub const DELETE_MESSAGE: i32 = 20;
    pub const BORDER: i32 = 21;
    pub const COMPASS: i32 = 22;
}

/// Parts of a border a client gets.
pub(crate) mod border {
    pub const SIZE: i32 = 0;
    pub const LERP: i32 = 1;
    pub const CENTER: i32 = 2;
    pub const WARNING_TIME: i32 = 3;
    pub const WARNING_DISTANCE: i32 = 4;
}

fn text(r: &mut WireReader<'_>) -> Result<String, i32> {
    r.str().map(str::to_owned).ok_or(-1)
}

fn dval(r: &mut WireReader<'_>) -> Result<f64, i32> {
    r.long().map(|v| f64::from_bits(v as u64)).ok_or(-1)
}

fn pos(r: &mut WireReader<'_>) -> Result<BlockPos, i32> {
    Ok(BlockPos {
        x: r.int().ok_or(-1)?,
        y: r.int().ok_or(-1)?,
        z: r.int().ok_or(-1)?,
    })
}

pub(crate) fn nbt(bytes: &[u8]) -> Result<magnetite_nbt::Tag, i32> {
    let mut b = bytes;
    match magnetite_nbt::read_network(&mut b) {
        Ok(Some(t @ magnetite_nbt::Tag::Compound(_))) => Ok(t),
        _ => Err(-1),
    }
}

// One side of a sign as the block entity saves it.
fn sign_side(lines: &[String], color: &str, glowing: bool) -> magnetite_nbt::Tag {
    use magnetite_nbt::{Compound, Tag};
    let mut c = Compound::new();
    let messages: Vec<Tag> = (0..4)
        .map(|i| {
            let json = lines.get(i).map_or("", String::as_str);
            if json.is_empty() {
                Tag::String(String::new())
            } else {
                Component::from_json_str(json).to_nbt()
            }
        })
        .collect();
    c.insert("messages".into(), Tag::List(messages));
    c.insert("color".into(), Tag::String(color.to_owned()));
    c.insert("has_glowing_text".into(), Tag::Byte(i8::from(glowing)));
    Tag::Compound(c)
}

/// Weather packets for a player.
pub(crate) fn weather_packets(rain: bool, thunder: bool) -> Vec<GameEvent> {
    let ev = |event, param| GameEvent { event, param };
    if rain {
        vec![
            ev(1, 0.0),
            ev(7, 1.0),
            ev(8, if thunder { 1.0 } else { 0.0 }),
        ]
    } else {
        vec![ev(2, 0.0), ev(7, 0.0), ev(8, 0.0)]
    }
}

/// The time packet of a player with a plugin time.
pub(crate) fn own_time(world: &SetTime, time: (i64, bool)) -> SetTime {
    let (ticks, relative) = time;
    SetTime {
        game_time: world.game_time,
        clocks: world
            .clocks
            .iter()
            .map(|c| ClockUpdate {
                clock: c.clock,
                // Relative time adds to the world clock.
                total_ticks: if relative {
                    c.total_ticks + ticks
                } else {
                    ticks
                },
                partial_tick: c.partial_tick,
                rate: if relative { c.rate } else { 0.0 },
            })
            .collect(),
    }
}

impl GameHost {
    /// Handles the client host call.
    pub(crate) fn plugin_client(&self, r: &mut WireReader<'_>) -> Result<(), i32> {
        let id = r.int().ok_or(-1)?;
        let op = r.int().ok_or(-1)?;
        let p = self.player(id).ok_or(-1)?;
        let link = &p.link;
        match op {
            sub::SIGN => {
                let at = pos(r)?;
                let kind = text(r)?;
                let mut lines = Vec::with_capacity(4);
                for _ in 0..4 {
                    lines.push(text(r)?);
                }
                let color = text(r)?;
                let glowing = r.int().ok_or(-1)? != 0;
                let mut tag = magnetite_nbt::Compound::new();
                tag.insert("front_text".into(), sign_side(&lines, &color, glowing));
                tag.insert("back_text".into(), sign_side(&[], "black", false));
                tag.insert("is_waxed".into(), magnetite_nbt::Tag::Byte(0));
                let kind = magnetite_data::registries::BLOCK_ENTITY_TYPE
                    .id(&kind)
                    .ok_or(-1)? as i32;
                link.send(&BlockEntityData {
                    pos: at,
                    kind,
                    tag: magnetite_nbt::Tag::Compound(tag),
                });
            }
            sub::BLOCK_DAMAGE => {
                let source = r.int().ok_or(-1)?;
                let at = pos(r)?;
                let stage = r.int().ok_or(-1)?;
                link.send(&BlockDestruction {
                    id: source,
                    pos: at,
                    // Any stage outside nought to nine clears the cracks.
                    progress: stage.clamp(-1, 255) as u8,
                });
            }
            sub::EQUIPMENT => {
                let entity_id = r.int().ok_or(-1)?;
                let n = r.int().ok_or(-1)?.clamp(0, 8);
                let mut slots = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    let slot = r.int().ok_or(-1)?;
                    let item = crate::plugin_events::parse_item(r.bytes().ok_or(-1)?);
                    slots.push((u8::try_from(slot).map_err(|_| -1)?, item));
                }
                if !slots.is_empty() {
                    link.send(&SetEquipment { entity_id, slots });
                }
            }
            sub::ENTITY_EVENT => {
                let entity_id = r.int().ok_or(-1)?;
                let event = r.int().ok_or(-1)? as i8;
                link.send(&EntityEvent { entity_id, event });
            }
            sub::BORDER => match r.int().ok_or(-1)? {
                border::SIZE => link.send(&SetBorderSize { size: dval(r)? }),
                border::LERP => link.send(&SetBorderLerpSize {
                    old_size: dval(r)?,
                    new_size: dval(r)?,
                    lerp_time: r.long().ok_or(-1)?,
                }),
                border::CENTER => link.send(&SetBorderCenter {
                    x: dval(r)?,
                    z: dval(r)?,
                }),
                border::WARNING_TIME => link.send(&SetBorderWarningDelay {
                    delay: r.int().ok_or(-1)?,
                }),
                border::WARNING_DISTANCE => link.send(&SetBorderWarningDistance {
                    distance: r.int().ok_or(-1)?,
                }),
                _ => return Err(-1),
            },
            sub::COMPASS => {
                let pos = GlobalPos {
                    dimension: text(r)?,
                    pos: pos(r)?,
                };
                link.send(&SetDefaultSpawnPosition {
                    pos,
                    yaw: dval(r)? as f32,
                    pitch: dval(r)? as f32,
                });
            }
            sub::HURT => {
                let entity = r.int().ok_or(-1)?;
                let yaw = dval(r)? as f32;
                link.send(&HurtAnimation { id: entity, yaw });
            }
            sub::EXPERIENCE => {
                let progress = dval(r)? as f32;
                let level = r.int().ok_or(-1)?;
                let total = r.int().ok_or(-1)?;
                link.send(&SetExperience {
                    progress,
                    level,
                    total,
                });
            }
            sub::HEALTH => {
                let health = dval(r)? as f32;
                let food = r.int().ok_or(-1)?;
                let saturation = dval(r)? as f32;
                link.send(&SetHealth {
                    health,
                    food,
                    saturation,
                });
            }
            sub::EFFECT | sub::EFFECT_REMOVE => {
                let entity_id = r.int().ok_or(-1)?;
                let effect = magnetite_data::registries::MOB_EFFECT
                    .id(&text(r)?)
                    .ok_or(-1)? as i32;
                if op == sub::EFFECT_REMOVE {
                    link.send(&RemoveMobEffect { entity_id, effect });
                } else {
                    let amplifier = r.int().ok_or(-1)?;
                    let duration = r.int().ok_or(-1)?;
                    let flags = r.int().ok_or(-1)?;
                    link.send(&UpdateMobEffect {
                        entity_id,
                        effect,
                        amplifier,
                        duration,
                        flags: flags as u8,
                    });
                }
            }
            sub::GAME_EVENT => {
                let event = r.int().ok_or(-1)?;
                let param = dval(r)? as f32;
                link.send(&GameEvent {
                    event: u8::try_from(event).map_err(|_| -1)?,
                    param,
                });
            }
            sub::BLOCK_ENTITY => {
                // From the snapshot data.
                let at = pos(r)?;
                let kind = text(r)?;
                let magnetite_nbt::Tag::Compound(data) = nbt(r.bytes().ok_or(-1)?)? else {
                    return Err(-1);
                };
                let state = r.int().unwrap_or(0).max(0) as u32;
                let be = magnetite_world::BlockEntity { kind, data };
                let (kind, tag) =
                    magnetite_world::Chunk::block_entity_update(&be, state).ok_or(-1)?;
                link.send(&BlockEntityData {
                    pos: at,
                    kind,
                    tag: magnetite_nbt::Tag::Compound(tag),
                });
            }
            sub::MAP => {
                let map_id = r.int().ok_or(-1)?;
                let scale = r.int().ok_or(-1)?;
                let locked = r.int().ok_or(-1)? != 0;
                let n = r.int().ok_or(-1)?.clamp(0, 256);
                let mut decorations = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    let kind = magnetite_data::registries::MAP_DECORATION_TYPE
                        .id(&text(r)?)
                        .map_or(0, |i| i as i32);
                    let x = r.int().ok_or(-1)? as i8;
                    let y = r.int().ok_or(-1)? as i8;
                    let rotation = r.int().ok_or(-1)? as i8;
                    let name = text(r)?;
                    decorations.push(MapDecoration {
                        kind,
                        x,
                        y,
                        rotation,
                        name: (!name.is_empty()).then(|| Component::from_json_str(&name)),
                    });
                }
                let colors = r.bytes().ok_or(-1)?;
                let color_patch = (colors.len() == 128 * 128).then(|| MapColorPatch {
                    width: 128,
                    height: 128,
                    start_x: 0,
                    start_y: 0,
                    colors: ByteArray(colors.to_vec()),
                });
                link.send(&MapItemData {
                    map_id,
                    scale: scale.clamp(0, 4) as i8,
                    locked,
                    decorations: Some(decorations),
                    color_patch,
                });
            }
            sub::LISTED => {
                let hi = r.long().ok_or(-1)? as u64;
                let lo = r.long().ok_or(-1)? as u64;
                let listed = r.int().ok_or(-1)? != 0;
                link.send(&PlayerInfoUpdate {
                    actions: info_action::UPDATE_LISTED,
                    entries: vec![PlayerInfoEntry {
                        uuid: uuid::Uuid::from_u64_pair(hi, lo),
                        listed,
                        ..Default::default()
                    }],
                });
            }
            sub::COMPLETIONS => {
                let action = r.int().ok_or(-1)?;
                let n = r.int().ok_or(-1)?.clamp(0, 4096);
                let mut entries = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    entries.push(text(r)?);
                }
                link.send(&CustomChatCompletions {
                    action: action.clamp(0, 2),
                    entries,
                });
            }
            sub::BOOK => {
                // The book sits in the main hand while the screen opens.
                let book = crate::plugin_events::parse_item(r.bytes().ok_or(-1)?);
                let held = p.held.load(std::sync::atomic::Ordering::Relaxed);
                let slot = 36 + held as i16;
                let before = p
                    .inventory
                    .lock()
                    .get(held as usize)
                    .cloned()
                    .unwrap_or_default();
                link.send(&ContainerSetSlot {
                    container_id: 0,
                    state_id: 0,
                    slot,
                    item: book,
                });
                link.send(&OpenBook { hand: 0 });
                link.send(&ContainerSetSlot {
                    container_id: 0,
                    state_id: 0,
                    slot,
                    item: before,
                });
            }
            sub::DIALOG => {
                // Zero closes the open dialog.
                let dialog = match r.int().ok_or(-1)? {
                    0 => {
                        link.send(&ClearDialogPlay);
                        return Ok(());
                    }
                    1 => magnetite_data::network::registry("minecraft:dialog")
                        .and_then(|reg| reg.id_of(r.str()?))
                        .map(|id| Holder::Reference(id as i32))
                        .ok_or(-1)?,
                    _ => Holder::Direct(nbt(r.bytes().ok_or(-1)?)?),
                };
                link.send(&ShowDialogPlay { dialog });
            }
            sub::DELETE_MESSAGE => {
                let full = r.bytes().and_then(|b| b.try_into().ok()).ok_or(-1)?;
                link.send(&DeleteChat {
                    signature: PackedSignature::Full(Box::new(MessageSignature(full))),
                });
            }
            sub::SIGN_EDITOR => {
                let at = pos(r)?;
                let front = r.int().ok_or(-1)? != 0;
                link.send(&OpenSignEditor {
                    pos: at,
                    side: i32::from(front),
                });
            }
            sub::TIME => {
                // A flag of minus one resets to the world time.
                let mode = r.int().ok_or(-1)?;
                let ticks = r.long().ok_or(-1)?;
                let world = *self.world.lock();
                let base = SetTime {
                    game_time: world[0],
                    clocks: vec![ClockUpdate {
                        clock: crate::commands::world_clock_id(),
                        total_ticks: world[1],
                        partial_tick: 0.0,
                        rate: if world[12] != 0 { 0.0 } else { 1.0 },
                    }],
                };
                let mut ops = self.player_ops.lock();
                if mode < 0 {
                    ops.time.remove(&id);
                    link.send(&base);
                } else {
                    let t = (ticks, mode != 0);
                    ops.time.insert(id, t);
                    link.send(&own_time(&base, t));
                }
            }
            sub::LEVEL_EVENT => {
                let kind = r.int().ok_or(-1)?;
                let at = pos(r)?;
                let data = r.int().ok_or(-1)?;
                let global = r.int().ok_or(-1)? != 0;
                link.send(&magnetite_protocol::packets::play::LevelEvent {
                    kind,
                    pos: at,
                    data,
                    global,
                });
            }
            sub::WEATHER => {
                // Minus one resets to the world weather.
                let mode = r.int().ok_or(-1)?;
                let bits = self.world.lock()[2];
                let mut ops = self.player_ops.lock();
                let rain = if mode < 0 {
                    ops.weather.remove(&id);
                    bits & 1 != 0
                } else {
                    ops.weather.insert(id, mode != 0);
                    mode != 0
                };
                for packet in weather_packets(rain, bits & 2 != 0) {
                    link.send(&packet);
                }
            }
            _ => return Err(-1),
        }
        Ok(())
    }
}

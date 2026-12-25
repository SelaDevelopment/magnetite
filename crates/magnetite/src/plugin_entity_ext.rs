// Bukkit and Paper state of minecarts, boats, potions, rockets and projectiles by property.

use crate::game::{Game, GameEntity};
use crate::plugin_things::{
    BOAT_DAMAGE, CART_BLOCK, CART_DAMAGE, CART_FUEL, CART_OFFSET, CLOUD_PARTICLE, CLOUD_RADIUS,
    Ctx, Prop, flag, item_named, long, meta_int, meta_item, numbers, text_of_uuid, vec_of,
    vec_text,
};
use magnetite_data::entity_data::{
    cushion, eye_of_ender, firework_rocket_entity as fw, ominous_item_spawner as spawner_item,
    throwable_item_projectile as thrown,
};
use magnetite_entity::Gone;
use magnetite_entity::loot_refill::{self, Due};
use magnetite_entity::{
    BlockView, BoatStatus, CartKind, Effect, Ext, GameOp, Missile, SplashHit, ThingKind,
    WIDEST_CLOUD, collect_boxes, mth,
};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ItemStack, MetaValue};

/// Saved key Paper keeps the loot refill state under.
const LOOTABLE: &str = "Paper.LootableData";

fn compound_bytes(c: &Compound) -> Prop {
    let mut bytes = Vec::new();
    magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(c.clone())));
    Prop::Bytes(bytes)
}

fn compound_of(v: &Prop) -> Option<Compound> {
    let Prop::Bytes(b) = v else {
        return None;
    };
    if b.is_empty() {
        return Some(Compound::new());
    }
    let mut r = b.as_slice();
    match magnetite_nbt::read_network(&mut r) {
        Ok(Some(Tag::Compound(c))) => Some(c),
        _ => None,
    }
}

fn status_number(s: BoatStatus) -> i64 {
    // Bukkit Boat.Status starts with NOT_IN_WORLD.
    match s {
        BoatStatus::InWater => 1,
        BoatStatus::UnderWater => 2,
        BoatStatus::UnderFlowingWater => 3,
        BoatStatus::OnLand => 4,
        BoatStatus::InAir => 5,
    }
}

// The custom drawn block of a minecart.
fn cart_block(e: &GameEntity) -> i32 {
    match e.meta.get(CART_BLOCK) {
        Some(MetaValue::OptionalBlockState(s)) => *s,
        _ => 0,
    }
}

// Loot table, seed and Paper refill data of a container entity.
fn read_loot(e: &GameEntity, key: &str) -> Option<Prop> {
    let rest = e.nbt_rest.as_deref();
    Some(match key {
        "loot_table" => Prop::Text(
            rest.and_then(|r| r.get("LootTable"))
                .and_then(Tag::as_str)
                .unwrap_or("")
                .to_owned(),
        ),
        "loot_seed" => long(
            rest.and_then(|r| r.get("LootTableSeed"))
                .and_then(Tag::as_i64)
                .unwrap_or(0),
        ),
        "lootable" => {
            let c = rest
                .and_then(|r| r.get(LOOTABLE))
                .and_then(Tag::as_compound)
                .cloned()
                .unwrap_or_default();
            compound_bytes(&c)
        }
        _ => return None,
    })
}

/// True while a chest vehicle holds a loot table that was not rolled yet.
pub(crate) fn sealed(e: &GameEntity) -> bool {
    let held = e.nbt_rest.as_ref();
    held.is_some_and(|r| loot_refill::sealed(r))
}

/// Rolls the loot a chest vehicle still holds back.
pub(crate) fn unpack(e: &mut GameEntity, opener: Option<&mut GameEntity>) {
    let by = opener.as_deref().filter(|o| o.is_player()).map(|o| o.uuid);
    let held = e.nbt_rest.as_ref();
    if held.is_none_or(|r| loot_refill::due(r, by) == Due::Nothing) {
        return;
    }
    let who = opener.as_deref().map(crate::cmd_host::killer_gear);
    let biomes = crate::host_loot_env::Biomes(e.dim);
    let table = e.unpack_chest(who.as_ref(), Some(&biomes));
    if let (Some(table), Some(p)) = (table, opener) {
        crate::advancements::fire(p, "minecraft:player_generates_container_loot", || {
            vec![("loot_tables", crate::advancements::Arg::Str(table))]
        });
    }
}

// Color of a cloud with no effects.
const PLAIN_CLOUD: i32 = 0xff38_5dc6_u32 as i32;

fn write_loot(e: &mut GameEntity, key: &str, v: &Prop) -> Option<Prop> {
    match key {
        "loot_table" => {
            let t = v.text()?;
            let rest = e.nbt_rest.get_or_insert_with(Default::default);
            if t.is_empty() {
                rest.shift_remove("LootTable");
                rest.shift_remove("LootTableSeed");
            } else {
                rest.insert("LootTable".into(), Tag::from(t));
            }
        }
        "loot_seed" => {
            let s = v.long()?;
            let rest = e.nbt_rest.get_or_insert_with(Default::default);
            rest.insert("LootTableSeed".into(), Tag::Long(s));
        }
        "lootable" => {
            let c = compound_of(v)?;
            let rest = e.nbt_rest.get_or_insert_with(Default::default);
            if c.is_empty() {
                rest.shift_remove(LOOTABLE);
            } else {
                rest.insert(LOOTABLE.into(), Tag::Compound(c));
            }
        }
        _ => return None,
    }
    Some(Prop::None)
}

/// One property of an entity of the ext module.
pub(crate) fn read_ext(e: &GameEntity, x: &Ext, key: &str) -> Option<Prop> {
    match x {
        Ext::Boat(b) => {
            if b.chest
                && let Some(p) = read_loot(e, key)
            {
                return Some(p);
            }
            Some(match key {
                "boat_status" => long(status_number(b.status)),
                "boat_max_speed" => Prop::Double(b.api.max_speed),
                "boat_occupied" => Prop::Double(b.api.occupied_deceleration),
                "boat_unoccupied" => Prop::Double(b.api.unoccupied_deceleration),
                "boat_land" => flag(b.api.work_on_land),
                "vehicle_damage" => Prop::Double(f64::from(b.damage)),
                _ => return None,
            })
        }
        Ext::Cart(c) => {
            if c.has_inventory()
                && let Some(p) = read_loot(e, key)
            {
                return Some(p);
            }
            Some(match key {
                "display_block" => {
                    let s = cart_block(e);
                    long(if s != 0 {
                        s as u32
                    } else {
                        crate::plugin_things::default_cart_block(c.kind, c.fuel > 0)
                    })
                }
                "display_custom" => flag(cart_block(e) != 0),
                "display_offset" => long(meta_int(e, CART_OFFSET, e.default_display_offset())),
                "vehicle_damage" => Prop::Double(f64::from(c.damage)),
                "flipped" => flag(c.flipped),
                "max_speed" => Prop::Double(c.api.max_speed),
                "slow_empty" => flag(c.api.slow_when_empty),
                "derailed" => vec_text(c.api.derailed),
                "flying" => vec_text(c.api.flying),
                "fuel" if c.kind == CartKind::Furnace => long(c.fuel),
                "push_x" if c.kind == CartKind::Furnace => Prop::Double(c.push.x),
                "push_z" if c.kind == CartKind::Furnace => Prop::Double(c.push.z),
                "cart_fuse" if c.kind == CartKind::Tnt => long(c.fuse),
                "cart_power" if c.kind == CartKind::Tnt => Prop::Double(f64::from(c.power)),
                "speed_factor" if c.kind == CartKind::Tnt => {
                    Prop::Double(f64::from(c.api.speed_factor))
                }
                "hopper_enabled" if c.kind == CartKind::Hopper => flag(c.enabled),
                "command" if c.kind == CartKind::CommandBlock => compound_bytes(&c.command_block),
                "last_output" if c.kind == CartKind::CommandBlock => Prop::Text(
                    match e.meta.get(
                        magnetite_data::entity_data::minecart_command_block::DATA_ID_LAST_OUTPUT
                            .index,
                    ) {
                        Some(MetaValue::Component(c)) => c.to_json().to_string(),
                        _ => String::new(),
                    },
                ),
                "spawner" if c.kind == CartKind::Spawner => compound_bytes(&c.spawner),
                _ => return None,
            })
        }
        Ext::Frame(f) => Some(match key {
            "frame_item" => Prop::Item(f.item.clone()),
            "frame_rotation" => long(f.rotation),
            "frame_fixed" => flag(f.fixed),
            "frame_visible" => flag(!f.invisible),
            "drop_chance" => Prop::Double(f64::from(f.drop_chance)),
            "facing" => long(f.dir),
            _ => return None,
        }),
        Ext::Painting(p) => Some(match key {
            "art" => Prop::Text(
                magnetite_data::network::registry("minecraft:painting_variant")
                    .and_then(|r| r.entries.get(p.variant as usize).map(|e| e.id.clone()))
                    .unwrap_or_default(),
            ),
            "facing" => long(p.dir),
            _ => return None,
        }),
        Ext::Potion(p) => match key {
            "thrown_item" => Some(Prop::Item(p.item.clone())),
            "potion_effects" => Some(Prop::Text(crate::plugin_things::text_of_effects(
                &crate::vehicles::potions::effects_of(&p.item),
            ))),
            _ => None,
        },
        Ext::Cloud(c) => Some(match key {
            "radius" => Prop::Double(f64::from(c.radius)),
            "duration" => long(c.duration),
            "wait" => long(c.wait_time),
            "reapply" => long(c.reapply_delay),
            "duration_on_use" => long(c.duration_on_use),
            "radius_on_use" => Prop::Double(f64::from(c.radius_on_use)),
            "radius_per_tick" => Prop::Double(f64::from(c.radius_per_tick)),
            "effects" => Prop::Text(crate::plugin_things::text_of_effects(
                c.effects.get(c.base..).unwrap_or(&[]),
            )),
            "base_potion" => Prop::Text(c.potion.clone().unwrap_or_default()),
            "color" if c.color == 0 && c.effects.is_empty() => long(PLAIN_CLOUD),
            "color" => long(c.color),
            "particle" => Prop::Text(
                magnetite_data::registries::PARTICLE_TYPE
                    .name(c.particle as u32)
                    .unwrap_or("minecraft:entity_effect")
                    .to_owned(),
            ),
            _ => return None,
        }),
        Ext::Firework(f) => Some(match key {
            "firework_item" => Prop::Item(f.item.clone()),
            "life" => long(f.life),
            "lifetime" => long(f.lifetime),
            "attached" => long(f.attached.unwrap_or(-1)),
            "shot_at_angle" => flag(f.shot_at_angle),
            _ => return None,
        }),
        Ext::Eye(d) => Some(match key {
            "eye_item" => Prop::Item(d.item.clone()),
            "eye_target" => d.target.map_or_else(|| Prop::Text(String::new()), vec_text),
            "eye_life" => long(d.life),
            "eye_drop" => flag(d.survive),
            _ => return None,
        }),
        Ext::ItemSpawner(d) => Some(match key {
            "spawner_item" => Prop::Item(
                meta_item(e, spawner_item::DATA_ITEM.index).unwrap_or_else(|| d.item.clone()),
            ),
            "spawn_after" => long(d.after),
            _ => return None,
        }),
        Ext::Missile(m) => match &**m {
            Missile::Bullet(b) => Some(match key {
                "bullet_target" => long(b.target.unwrap_or(-1)),
                "bullet_target_uuid" => text_of_uuid(b.target_uuid),
                "steps" => long(b.steps),
                "bullet_dir" => long(b.dir.map_or(-1, i64::from)),
                "target_delta" => vec_text(b.target_delta),
                _ => return None,
            }),
            Missile::Fangs(f) => match key {
                "warmup" => Some(long(f.warmup)),
                _ => None,
            },
            Missile::Cushion(c) => match key {
                "cushion_color" => Some(long(*c)),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

/// Writes one property of an entity of the ext module.
pub(crate) fn apply_ext(e: &mut GameEntity, key: &str, v: &Prop, ctx: &Ctx) -> Option<Prop> {
    if let Some(slot) = key.strip_prefix("slot_") {
        let slot: usize = slot.parse().ok()?;
        let item = v.item()?;
        unpack(e, None);
        let items = match e.ext_mut()? {
            Ext::Boat(b) if b.chest => &mut b.items,
            Ext::Cart(c) if c.has_inventory() => &mut c.items,
            _ => return None,
        };
        *items.get_mut(slot)? = item;
        return Some(Prop::None);
    }
    let lootable = match e.ext()? {
        Ext::Boat(b) => b.chest,
        Ext::Cart(c) => c.has_inventory(),
        _ => false,
    };
    if lootable && matches!(key, "loot_table" | "loot_seed" | "lootable") {
        return write_loot(e, key, v);
    }
    let kind = match e.ext()? {
        Ext::Boat(_) => 0,
        Ext::Cart(_) => 1,
        Ext::Frame(_) => 2,
        Ext::Potion(_) => 3,
        Ext::Cloud(_) => 4,
        Ext::Firework(_) => 5,
        Ext::Eye(_) => 6,
        Ext::ItemSpawner(_) => 7,
        Ext::Missile(_) => 8,
        _ => return None,
    };
    match kind {
        0 => apply_boat(e, key, v),
        1 => apply_cart(e, key, v),
        2 => apply_frame(e, key, v),
        3 => {
            if key != "thrown_item" {
                return None;
            }
            let item = v.item()?;
            if let Some(Ext::Potion(p)) = e.ext_mut() {
                p.item = item.clone();
            }
            e.meta
                .set(thrown::DATA_ITEM_STACK.index, MetaValue::ItemStack(item));
            Some(Prop::None)
        }
        4 => apply_cloud(e, key, v),
        5 => apply_firework(e, key, v, ctx),
        6 => apply_eye(e, key, v),
        7 => {
            let Some(Ext::ItemSpawner(d)) = e.ext_mut() else {
                return None;
            };
            match key {
                "spawner_item" => {
                    let item = v.item()?;
                    d.item = item.clone();
                    e.meta
                        .set(spawner_item::DATA_ITEM.index, MetaValue::ItemStack(item));
                }
                "spawn_after" => d.after = v.long()?,
                _ => return None,
            }
            Some(Prop::None)
        }
        _ => apply_missile(e, key, v, ctx),
    }
}

fn apply_boat(e: &mut GameEntity, key: &str, v: &Prop) -> Option<Prop> {
    let Some(Ext::Boat(b)) = e.ext_mut() else {
        return None;
    };
    match key {
        "boat_max_speed" => b.api.max_speed = v.double()?,
        "boat_occupied" => b.api.occupied_deceleration = v.double()?,
        "boat_unoccupied" => b.api.unoccupied_deceleration = v.double()?,
        "boat_land" => b.api.work_on_land = v.flag()?,
        "vehicle_damage" => {
            b.damage = v.double()? as f32;
            let d = b.damage;
            e.meta.set(BOAT_DAMAGE, MetaValue::Float(d));
        }
        _ => return None,
    }
    Some(Prop::None)
}

fn apply_cart(e: &mut GameEntity, key: &str, v: &Prop) -> Option<Prop> {
    match key {
        "display_block" => {
            let s = v.int()?.max(0);
            if s != 0 {
                magnetite_data::blocks::block_of_state(s as u32)?;
            }
            e.meta.set(CART_BLOCK, MetaValue::OptionalBlockState(s));
            return Some(Prop::None);
        }
        "display_offset" => {
            e.meta.set(CART_OFFSET, MetaValue::Int(v.int()?));
            return Some(Prop::None);
        }
        "last_output" => {
            let json = v.text()?.to_owned();
            if let Some(Ext::Cart(c)) = e.ext_mut() {
                if json.is_empty() {
                    c.command_block.shift_remove("LastOutput");
                } else {
                    let comp = magnetite_text::Component::from_json_str(&json);
                    c.command_block.insert("LastOutput".into(), comp.to_nbt());
                }
            }
            e.sync_command_cart();
            return Some(Prop::None);
        }
        "command" => {
            let tag = compound_of(v)?;
            if let Some(Ext::Cart(c)) = e.ext_mut() {
                if c.kind != CartKind::CommandBlock {
                    return None;
                }
                c.command_block = tag;
            }
            e.sync_command_cart();
            return Some(Prop::None);
        }
        _ => {}
    }
    let mut meta = None;
    {
        let Some(Ext::Cart(c)) = e.ext_mut() else {
            return None;
        };
        match key {
            "vehicle_damage" => {
                c.damage = v.double()? as f32;
                meta = Some((CART_DAMAGE, MetaValue::Float(c.damage)));
            }
            "max_speed" => c.api.max_speed = v.double()?.max(0.0),
            "slow_empty" => c.api.slow_when_empty = v.flag()?,
            "derailed" => c.api.derailed = vec_of(v)?,
            "flying" => c.api.flying = vec_of(v)?,
            "fuel" if c.kind == CartKind::Furnace => {
                c.fuel = v.int()?.max(0);
                meta = Some((CART_FUEL, MetaValue::Boolean(c.fuel > 0)));
            }
            "push_x" if c.kind == CartKind::Furnace => c.push.x = v.double()?,
            "push_z" if c.kind == CartKind::Furnace => c.push.z = v.double()?,
            "cart_fuse" if c.kind == CartKind::Tnt => c.fuse = v.int()?.max(-1),
            "cart_power" if c.kind == CartKind::Tnt => {
                c.power = (v.double()? as f32).clamp(0.0, 128.0)
            }
            "speed_factor" if c.kind == CartKind::Tnt => {
                c.api.speed_factor = (v.double()? as f32).clamp(0.0, 128.0)
            }
            "hopper_enabled" if c.kind == CartKind::Hopper => c.enabled = v.flag()?,
            "spawner" if c.kind == CartKind::Spawner => c.spawner = compound_of(v)?,
            _ => return None,
        }
    }
    if let Some((i, m)) = meta {
        e.meta.set(i, m);
    }
    Some(Prop::None)
}

fn apply_frame(e: &mut GameEntity, key: &str, v: &Prop) -> Option<Prop> {
    match key {
        "frame_item" => {
            let mut quiet = Vec::new();
            e.set_frame_item(v.item()?, false, &mut quiet);
            return Some(Prop::None);
        }
        "frame_rotation" => {
            let mut quiet = Vec::new();
            e.set_frame_rotation(v.int()?, &mut quiet);
            return Some(Prop::None);
        }
        "frame_visible" => {
            let visible = v.flag()?;
            if let Some(Ext::Frame(f)) = e.ext_mut() {
                f.invisible = !visible;
            }
            e.set_shared_flag(5, !visible);
            return Some(Prop::None);
        }
        _ => {}
    }
    let Some(Ext::Frame(f)) = e.ext_mut() else {
        return None;
    };
    match key {
        "frame_fixed" => f.fixed = v.flag()?,
        "drop_chance" => f.drop_chance = (v.double()? as f32).clamp(0.0, 1.0),
        _ => return None,
    }
    Some(Prop::None)
}

fn apply_cloud(e: &mut GameEntity, key: &str, v: &Prop) -> Option<Prop> {
    let mut radius_meta = None;
    let mut particle_meta = None;
    {
        let Some(Ext::Cloud(c)) = e.ext_mut() else {
            return None;
        };
        match key {
            "radius" => {
                c.radius = mth::clamp(v.double()? as f32, 0.0, WIDEST_CLOUD);
                radius_meta = Some(c.radius);
            }
            "duration" => c.duration = v.int()?,
            "wait" => c.wait_time = v.int()?,
            "reapply" => c.reapply_delay = v.int()?,
            "duration_on_use" => c.duration_on_use = v.int()?,
            "radius_on_use" => c.radius_on_use = v.double()? as f32,
            "radius_per_tick" => c.radius_per_tick = v.double()? as f32,
            "effects" => {
                let custom = crate::plugin_things::effects_of_text(v.text()?)?;
                c.effects.truncate(c.base);
                c.effects.extend(custom);
            }
            "base_potion" => {
                let name = v.text()?;
                let base = if name.is_empty() {
                    Vec::new()
                } else {
                    let short = name.strip_prefix("minecraft:").unwrap_or(name);
                    magnetite_data::registries::POTION.id(short)?;
                    crate::plugin_things::potion_table(name)
                };
                let custom: Vec<_> = c.effects.drain(c.base.min(c.effects.len())..).collect();
                c.base = base.len();
                c.effects = base;
                c.effects.extend(custom);
                c.potion = (!name.is_empty()).then(|| {
                    format!(
                        "minecraft:{}",
                        name.strip_prefix("minecraft:").unwrap_or(name)
                    )
                });
            }
            "color" => {
                c.color = v.int()?;
                let p = magnetite_data::registries::PARTICLE_TYPE.name(c.particle as u32)?;
                // A particle a plugin chose keeps its own options.
                if p == "minecraft:entity_effect" {
                    particle_meta = crate::plugin_things::particle_of(p, c.color);
                }
            }
            "particle" => {
                let p = crate::plugin_things::particle_of(v.text()?, c.color)?;
                c.particle = p.kind;
                particle_meta = Some(p);
            }
            _ => return None,
        }
    }
    if let Some(r) = radius_meta {
        e.meta.set(CLOUD_RADIUS, MetaValue::Float(r));
    }
    if let Some(p) = particle_meta {
        e.meta.set(CLOUD_PARTICLE, MetaValue::Particle(p));
    }
    Some(Prop::None)
}

fn apply_firework(e: &mut GameEntity, key: &str, v: &Prop, ctx: &Ctx) -> Option<Prop> {
    let mut meta = None;
    {
        let Some(Ext::Firework(f)) = e.ext_mut() else {
            return None;
        };
        match key {
            "firework_item" => {
                f.item = v.item()?;
                meta = Some((
                    fw::DATA_ID_FIREWORKS_ITEM.index,
                    MetaValue::ItemStack(f.item.clone()),
                ));
            }
            "life" => f.life = v.int()?,
            "lifetime" => f.lifetime = v.int()?,
            "attached" => {
                let id = v.int()?;
                f.attached = ctx.other_id(id);
                meta = Some((
                    fw::DATA_ATTACHED_TO_TARGET.index,
                    MetaValue::OptionalUnsignedInt(f.attached),
                ));
            }
            "shot_at_angle" => {
                f.shot_at_angle = v.flag()?;
                meta = Some((
                    fw::DATA_SHOT_AT_ANGLE.index,
                    MetaValue::Boolean(f.shot_at_angle),
                ));
            }
            _ => return None,
        }
    }
    if let Some((i, m)) = meta {
        e.meta.set(i, m);
    }
    Some(Prop::None)
}

fn apply_eye(e: &mut GameEntity, key: &str, v: &Prop) -> Option<Prop> {
    if key == "eye_signal" {
        // Aims.
        e.signal_eye(vec_of(v)?);
        return Some(Prop::None);
    }
    let Some(Ext::Eye(d)) = e.ext_mut() else {
        return None;
    };
    match key {
        "eye_item" => {
            let mut item = v.item()?;
            if item.is_empty() {
                item = item_named("ender_eye");
            }
            item.count = 1;
            d.item = item.clone();
            e.meta.set(
                eye_of_ender::DATA_ITEM_STACK.index,
                MetaValue::ItemStack(item),
            );
        }
        "eye_target" => d.target = Some(vec_of(v)?),
        "eye_life" => d.life = v.int()?,
        "eye_drop" => d.survive = v.flag()?,
        _ => return None,
    }
    Some(Prop::None)
}

fn apply_missile(e: &mut GameEntity, key: &str, v: &Prop, ctx: &Ctx) -> Option<Prop> {
    let mut color = None;
    match e.missile_mut()? {
        Missile::Bullet(b) => match key {
            "bullet_target" => {
                let id = v.int()?;
                b.target = ctx.other_id(id);
                b.target_uuid = ctx.other_uuid(id);
            }
            "steps" => b.steps = v.int()?,
            "bullet_dir" => {
                let d = v.int()?;
                b.dir = (0..6).contains(&d).then_some(d as u8);
            }
            "target_delta" => b.target_delta = vec_of(v)?,
            _ => return None,
        },
        Missile::Fangs(f) => match key {
            "warmup" => f.warmup = v.int()?,
            _ => return None,
        },
        Missile::Cushion(c) => match key {
            "cushion_color" => {
                // The dye id.
                *c = (v.int()? & 15) as u8;
                color = Some(i32::from(*c));
            }
            _ => return None,
        },
        _ => return None,
    }
    if let Some(c) = color {
        e.meta
            .set(cushion::DATA_COLOR.index, MetaValue::DyeColor(c));
    }
    Some(Prop::None)
}

/// The slots of a minecart or boat with a chest.
pub(crate) fn container_items(e: &GameEntity) -> Option<Vec<ItemStack>> {
    match e.ext()? {
        Ext::Boat(b) if b.chest => Some(b.items.clone()),
        Ext::Cart(c) if c.has_inventory() => Some(c.items.clone()),
        _ => None,
    }
}

// Block reads of the active world.
struct Blocks<'a>(&'a magnetite_lattice::ChunkMap, u8);

impl BlockView for Blocks<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        if !crate::dimension::in_build_height(self.1, y) {
            return 0;
        }
        self.0
            .get(&magnetite_world::ChunkPos::new(x >> 4, z >> 4))
            // Safe because plugin calls run in the main window with no stage running.
            .map_or(0, |c| {
                unsafe { c.get() }.block((x & 15) as usize, y, (z & 15) as usize)
            })
    }
}

// One block of a view.
struct One<'a, V: BlockView>(&'a V, [i32; 3]);

impl<V: BlockView> BlockView for One<'_, V> {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        if [x, y, z] == self.1 {
            self.0.block(x, y, z)
        } else {
            0
        }
    }
}

// Blocks an arrow in the ground touches.
fn attached_blocks(game: &mut Game, id: i32) -> Option<Prop> {
    let e = game.ent(id)?;
    let in_ground = matches!(
        e.thing().map(|t| &t.kind),
        Some(ThingKind::Arrow {
            in_ground: true,
            ..
        })
    );
    if !in_ground {
        return Some(Prop::Text(String::new()));
    }
    let (dim, area) = (e.dim, e.bbox().inflate(0.06, 0.06, 0.06));
    game.with_dim(dim, |g| {
        let view = Blocks(&g.chunks, dim);
        let mut out = Vec::new();
        for x in mth::floor(area.min.x)..=mth::floor(area.max.x) {
            for y in mth::floor(area.min.y)..=mth::floor(area.max.y) {
                for z in mth::floor(area.min.z)..=mth::floor(area.max.z) {
                    if !collect_boxes(&One(&view, [x, y, z]), &area).is_empty() {
                        out.push(format!("{x},{y},{z}"));
                    }
                }
            }
        }
        Prop::Text(out.join(";"))
    })
}

// Turns a frame or painting.
fn set_facing(game: &mut Game, id: i32, v: &Prop) -> Option<Prop> {
    let n = numbers(v.text()?)?;
    let (dir, force) = (*n.first()? as u8, n.get(1).is_some_and(|f| *f != 0.0));
    let e = game.ent(id)?;
    let old = e.hanging().map(|h| h.1)?;
    let dim = e.dim;
    if !game.entities.get_mut(id)?.set_hanging_facing(dir) {
        return None;
    }
    if force || survives(game, id, dim) {
        return Some(flag(true));
    }
    game.entities.get_mut(id)?.set_hanging_facing(old);
    Some(flag(false))
}

fn survives(game: &mut Game, id: i32, dim: u8) -> bool {
    let Some(e) = game.ent(id) else {
        return false;
    };
    let (block, dir, size) = match e.ext() {
        Some(Ext::Frame(f)) => (f.block, f.dir, None),
        Some(Ext::Painting(p)) => (p.block, p.dir, Some([p.width, p.height])),
        _ => return false,
    };
    game.with_dim(dim, |g| {
        GameEntity::can_hang(&Blocks(&g.chunks, dim), block, dir, size)
    })
    .unwrap_or(false)
}

// Block reads of any world through the main window.
struct WorldBlocks(u8);

impl BlockView for WorldBlocks {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        let mut out = 0;
        crate::world_access::read_blocks_dim(self.0, &[[x, y, z]], |_, r| {
            if let crate::world_access::Read::State(s) = r {
                out = s;
            }
        });
        out
    }
}

/// Runs a world write on an entity still in the spawn queue. None for a plain property.
pub(crate) fn act_queued(e: &mut GameEntity, dim: u8, key: &str, v: &Prop) -> Option<Option<Prop>> {
    match key {
        // Not in the world yet.
        "frame_item_sound" => Some(v.item().and_then(|item| {
            let mut quiet = Vec::new();
            e.set_frame_item(item, false, &mut quiet)
                .then_some(Prop::None)
        })),
        "facing" => Some(facing_queued(e, dim, v)),
        _ => None,
    }
}

// Turns a frame or painting of the spawn queue.
fn facing_queued(e: &mut GameEntity, dim: u8, v: &Prop) -> Option<Prop> {
    let n = numbers(v.text()?)?;
    let (dir, force) = (*n.first()? as u8, n.get(1).is_some_and(|f| *f != 0.0));
    let old = e.hanging().map(|h| h.1)?;
    if !e.set_hanging_facing(dir) {
        return None;
    }
    let (block, dir, size) = match e.ext() {
        Some(Ext::Frame(f)) => (f.block, f.dir, None),
        Some(Ext::Painting(p)) => (p.block, p.dir, Some([p.width, p.height])),
        _ => return None,
    };
    if force || GameEntity::can_hang(&WorldBlocks(dim), block, dir, size) {
        return Some(flag(true));
    }
    e.set_hanging_facing(old);
    Some(flag(false))
}

// Changes the variant of a painting.
fn set_art(game: &mut Game, id: i32, v: &Prop) -> Option<Prop> {
    let s = v.text()?;
    let (name, force) = match s.rsplit_once(',') {
        Some((n, f)) => (n, f == "1"),
        None => (s, false),
    };
    let reg = magnetite_data::network::registry("minecraft:painting_variant")?;
    let full = if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    };
    let variant = reg.id_of(&full)? as i32;
    let short = full.strip_prefix("minecraft:").unwrap_or(&full);
    let d = magnetite_data::files::data_json(&format!("painting_variant/{short}.json"))?;
    let size = [
        d["width"].as_i64().unwrap_or(1) as i32,
        d["height"].as_i64().unwrap_or(1) as i32,
    ];
    let e = game.ent(id)?;
    let Some(Ext::Painting(p)) = e.ext() else {
        return None;
    };
    let (old, old_size, dim) = (p.variant, [p.width, p.height], e.dim);
    game.entities
        .get_mut(id)?
        .set_painting_variant(variant, size);
    if force || survives(game, id, dim) {
        return Some(flag(true));
    }
    game.entities
        .get_mut(id)?
        .set_painting_variant(old, old_size);
    Some(flag(false))
}

/// True for a write that only works on an entity in the store.
pub(crate) fn needs_world(key: &str, v: &Prop) -> bool {
    match key {
        "item_health" => v.int().is_some_and(|h| h <= 0),
        _ => matches!(
            key,
            "art"
                | "splash"
                | "frame_item"
                | "frame_rotation"
                | "wind_explode"
                | "cart_prime"
                | "cart_explode"
                | "pull"
                | "retrieve"
                | "bullet_target"
        ),
    }
}

/// Runs a write that needs the whole game.
pub(crate) fn act(game: &mut Game, id: i32, key: &str, v: &Prop) -> Option<Option<Prop>> {
    Some(match key {
        "attached_blocks" => attached_blocks(game, id),
        "facing" => set_facing(game, id, v),
        "art" => set_art(game, id, v),
        "item_health" if v.int().is_some_and(|h| h <= 0) => {
            // A destroyed item vanishes.
            game.ent(id)?.item()?;
            game.apply_effects(vec![Effect::Remove(id, Gone::Plugin)]);
            Some(Prop::None)
        }
        "splash" => splash(game, id),
        "frame_item" | "frame_rotation" => {
            let mut fx = Vec::new();
            let e = game.entities.get_mut(id)?;
            let ok = match key {
                "frame_item" => e.set_frame_item(v.item()?, false, &mut fx),
                _ => e.set_frame_rotation(v.int()?, &mut fx),
            };
            game.apply_effects(fx);
            ok.then_some(Prop::None)
        }
        "frame_item_sound" => {
            let mut fx = Vec::new();
            let ok = game
                .entities
                .get_mut(id)?
                .set_frame_item(v.item()?, true, &mut fx);
            game.apply_effects(fx);
            ok.then_some(Prop::None)
        }
        "wind_explode" => {
            let e = game.ent(id)?;
            let Some(Missile::Wind(w)) = e.missile() else {
                return Some(None);
            };
            let t = e.thing()?;
            let burst = e.burst_size(w.breeze).map(|size| {
                Effect::Game(GameOp::WindBurst {
                    pos: e.pos,
                    source: id,
                    owner: t.owner,
                    by_player: t.owner_is_player,
                    breeze: w.breeze,
                    size,
                })
            });
            let mut fx: Vec<Effect> = burst.into_iter().collect();
            fx.push(Effect::Remove(id, Gone::Explode));
            game.apply_effects(fx);
            Some(Prop::None)
        }
        "cart_prime" | "cart_explode" => {
            let mut fx = Vec::new();
            let e = game.entities.get_mut(id)?;
            let ok = if key == "cart_prime" {
                e.prime_minecart(&mut fx)
            } else {
                let speed = v
                    .double()
                    .unwrap_or_else(|| e.vel.horizontal_distance_sqr());
                e.explode_minecart(speed, &mut fx)
            };
            game.apply_effects(fx);
            ok.then_some(Prop::None)
        }
        "pull" => pull(game, id),
        "retrieve" => retrieve(game, id, v),
        _ => return None,
    })
}

fn splash(game: &mut Game, id: i32) -> Option<Prop> {
    let e = game.ent(id)?;
    let Some(Ext::Potion(p)) = e.ext() else {
        return None;
    };
    let t = e.thing()?;
    let hit = SplashHit {
        pos: e.pos,
        item: p.item.clone(),
        owner: t.owner,
        by_player: t.owner_is_player,
        lingering: p.lingering,
        hit: None,
        potion: id,
        block: None,
    };
    if let Some(e) = game.entities.get_mut(id) {
        e.removed = true;
    }
    game.apply_effects(vec![
        Effect::Splash(Box::new(hit)),
        Effect::Remove(id, Gone::Hit),
    ]);
    Some(Prop::None)
}

// Pulls the hooked entity towards the angler.
fn pull(game: &mut Game, id: i32) -> Option<Prop> {
    let e = game.ent(id)?;
    e.bobber_data()?;
    let owner = e.thing()?.owner.and_then(|o| game.ent(o));
    let mut fx = Vec::new();
    let pulled = owner.is_some_and(|o| e.pull_hooked(o.pos, &mut fx));
    game.apply_effects(fx);
    Some(flag(pulled))
}

// Reels the hook in for the angler holding a rod in a hand and answers the rod wear.
fn retrieve(game: &mut Game, id: i32, v: &Prop) -> Option<Prop> {
    let hand = v.int()?;
    let e = game.ent(id)?;
    let owner = e.thing()?.owner?;
    let p = game.ent(owner)?;
    let sim = p.player()?;
    let slot = if hand == 0 {
        sim.inventory.selected
    } else {
        magnetite_inventory::menu::OFFHAND
    };
    let rod = magnetite_data::registries::ITEM.id("fishing_rod");
    if sim.inventory.slots.get(slot).map(|s| s.item as u32) != rod {
        return None;
    }
    let by = crate::fishing::angler(p, hand as u8);
    let mut fx = Vec::new();
    let reel = game.entities.get_mut(id)?.reel_in(&by, &mut fx);
    game.apply_effects(fx);
    Some(long(reel.wear))
}

impl Ctx {
    /// The id of the other entity a write named.
    pub(crate) fn other_id(&self, id: i32) -> Option<i32> {
        self.other.filter(|o| o.id == id && id >= 0).map(|o| o.id)
    }

    /// The uuid of the other entity a write named.
    pub(crate) fn other_uuid(&self, id: i32) -> Option<uuid::Uuid> {
        self.other.filter(|o| o.id == id).map(|o| o.uuid)
    }
}

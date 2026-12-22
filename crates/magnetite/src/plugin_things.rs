// Bukkit and Paper state of non living entities by property name.

use crate::game::{Game, GameEntity};
use crate::host_ops::Pending;
use crate::plugin_events::{item as put_item, parse_item};
use crate::plugin_goals::Surroundings;
use crate::settled::Settled;
use magnetite_data::entity_data::{
    abstract_arrow, arrow as tipped, display as dd, display_block_display as bd,
    display_item_display as idd, display_text_display as td, end_crystal, experience_orb,
    fireball as fb, interaction as it, primed_tnt, throwable_item_projectile as thrown,
    thrown_trident, wither_skull,
};
use magnetite_entity::item_info::{potion_contents, set_potion_contents};
use magnetite_entity::{
    BobberState, Body, CartKind, EffectSpec, Ext, Hooked, Missile, NearEntity, Pickup, ThingKind,
    Vec3,
};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_protocol::types::{BlockPos, ItemStack, MetaValue, Particle, ParticleOptions};
use uuid::Uuid;

/// Item age meaning never despawn.
pub(crate) const NO_AGE: i32 = -32768;
/// Pickup delay meaning never.
pub(crate) const NEVER: i32 = 32767;
/// Minecart synched data of the damage, the drawn block, its offset and the furnace fuel.
pub(crate) const CART_DAMAGE: u8 = 10;
pub(crate) const CART_BLOCK: u8 = 11;
pub(crate) const CART_OFFSET: u8 = 12;
pub(crate) const CART_FUEL: u8 = 13;
/// Boat synched data of the damage.
pub(crate) const BOAT_DAMAGE: u8 = 10;
/// Area effect cloud synched data.
pub(crate) const CLOUD_RADIUS: u8 = 8;
pub(crate) const CLOUD_PARTICLE: u8 = 10;

/// One property value on the wire.
#[derive(Debug, Clone)]
pub(crate) enum Prop {
    None,
    Long(i64),
    Double(f64),
    Text(String),
    Item(ItemStack),
    Bytes(Vec<u8>),
}

impl Prop {
    fn read(r: &mut WireReader<'_>) -> Option<Self> {
        Some(match r.int()? {
            0 => Self::None,
            1 => Self::Long(r.long()?),
            2 => Self::Double(f64::from_bits(r.long()? as u64)),
            3 => Self::Text(r.str()?.to_owned()),
            4 => Self::Item(parse_item(r.bytes()?)),
            5 => Self::Bytes(r.bytes()?.to_vec()),
            _ => return None,
        })
    }

    fn write(&self, w: &mut WireWriter) {
        match self {
            Self::None => {
                w.int(0);
            }
            Self::Long(v) => {
                w.int(1).long(*v);
            }
            Self::Double(v) => {
                w.int(2).double(*v);
            }
            Self::Text(s) => {
                w.int(3).str(s);
            }
            Self::Item(s) => {
                w.int(4);
                put_item(w, s);
            }
            Self::Bytes(b) => {
                w.int(5).bytes(b);
            }
        }
    }

    pub(crate) fn long(&self) -> Option<i64> {
        match self {
            Self::Long(v) => Some(*v),
            Self::Double(v) => Some(*v as i64),
            _ => None,
        }
    }

    pub(crate) fn int(&self) -> Option<i32> {
        self.long()
            .map(|v| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32)
    }

    pub(crate) fn flag(&self) -> Option<bool> {
        self.long().map(|v| v != 0)
    }

    pub(crate) fn double(&self) -> Option<f64> {
        match self {
            Self::Double(v) => Some(*v),
            Self::Long(v) => Some(*v as f64),
            _ => None,
        }
    }

    pub(crate) fn text(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s),
            _ => None,
        }
    }

    pub(crate) fn item(&self) -> Option<ItemStack> {
        match self {
            Self::Item(s) => Some(s.clone()),
            Self::None => Some(ItemStack::empty()),
            _ => None,
        }
    }
}

pub(crate) fn flag(b: bool) -> Prop {
    Prop::Long(i64::from(b))
}

pub(crate) fn long(v: impl Into<i64>) -> Prop {
    Prop::Long(v.into())
}

pub(crate) fn text_of_uuid(u: Option<Uuid>) -> Prop {
    Prop::Text(u.map_or_else(String::new, |u| u.to_string()))
}

pub(crate) fn uuid_of(v: &Prop) -> Option<Option<Uuid>> {
    let s = v.text()?;
    if s.is_empty() {
        return Some(None);
    }
    Uuid::parse_str(s).ok().map(Some)
}

// Numbers of a comma separated text.
pub(crate) fn numbers(s: &str) -> Option<Vec<f64>> {
    let v: Vec<f64> = s
        .split(',')
        .map(|p| p.trim().parse::<f64>())
        .collect::<Result<_, _>>()
        .ok()?;
    v.iter().all(|f| f.is_finite()).then_some(v)
}

pub(crate) fn vec_of(v: &Prop) -> Option<Vec3> {
    match numbers(v.text()?)?.as_slice() {
        [x, y, z] => Some(Vec3::new(*x, *y, *z)),
        _ => None,
    }
}

pub(crate) fn vec_text(v: Vec3) -> Prop {
    Prop::Text(format!("{},{},{}", v.x, v.y, v.z))
}

pub(crate) fn meta_item(e: &GameEntity, index: u8) -> Option<ItemStack> {
    match e.meta.get(index) {
        Some(MetaValue::ItemStack(s)) => Some(s.clone()),
        _ => None,
    }
}

pub(crate) fn meta_byte(e: &GameEntity, index: u8, default: i8) -> i8 {
    match e.meta.get(index) {
        Some(MetaValue::Byte(b)) => *b,
        _ => default,
    }
}

pub(crate) fn meta_int(e: &GameEntity, index: u8, default: i32) -> i32 {
    match e.meta.get(index) {
        Some(MetaValue::Int(v)) => *v,
        _ => default,
    }
}

pub(crate) fn meta_float(e: &GameEntity, index: u8, default: f32) -> f32 {
    match e.meta.get(index) {
        Some(MetaValue::Float(v)) => *v,
        _ => default,
    }
}

pub(crate) fn meta_bool(e: &GameEntity, index: u8, default: bool) -> bool {
    match e.meta.get(index) {
        Some(MetaValue::Boolean(v)) => *v,
        _ => default,
    }
}

pub(crate) fn item_named(name: &str) -> ItemStack {
    let id = magnetite_data::registries::ITEM.id(name).unwrap_or(0);
    ItemStack::new(id as i32, 1)
}

pub(crate) fn short(e: &GameEntity) -> &'static str {
    e.kind
        .name
        .strip_prefix("minecraft:")
        .unwrap_or(e.kind.name)
}

pub(crate) fn block_default(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).unwrap_or(0)
}

/// The effects of a base potion by name.
pub(crate) fn potion_table(name: &str) -> Vec<EffectSpec> {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    crate::survival::consume::potion_effects(short)
        .iter()
        .filter_map(|&(eff, amplifier, duration)| {
            Some(EffectSpec {
                effect: magnetite_data::registries::MOB_EFFECT.id(eff)? as i32,
                amplifier,
                duration,
                ambient: false,
                visible: true,
                icon: true,
                hidden: None,
            })
        })
        .collect()
}

/// The base potion an item carries.
pub(crate) fn potion_of(item: &ItemStack) -> Option<String> {
    use magnetite_protocol::types::ComponentValue;
    match magnetite_entity::item_info::patched(item, "potion_contents") {
        Some(ComponentValue::PotionContents(pc)) => {
            let p = pc.potion.as_ref()?;
            magnetite_data::registries::POTION
                .name(p.0 as u32)
                .map(|n| format!("minecraft:{}", n.strip_prefix("minecraft:").unwrap_or(n)))
        }
        _ => None,
    }
}

/// The custom effects of potion contents.
pub(crate) fn custom_effects(pc: &magnetite_protocol::types::PotionContents) -> Vec<EffectSpec> {
    pc.custom_effects
        .iter()
        .map(|s| EffectSpec::of_details(s.effect, &s.details))
        .collect()
}

/// Lets the entity crate read the base potion table.
pub(crate) fn install() {
    magnetite_entity::set_potion_table(potion_table);
}

fn effect_text(s: &EffectSpec) -> String {
    let name = magnetite_data::registries::MOB_EFFECT
        .name(s.effect as u32)
        .unwrap_or("");
    format!(
        "{},{},{},{},{},{}",
        name,
        s.amplifier,
        s.duration,
        u8::from(s.ambient),
        u8::from(s.visible),
        u8::from(s.icon)
    )
}

fn effect_of(s: &str) -> Option<EffectSpec> {
    let p: Vec<&str> = s.split(',').collect();
    let [name, amp, dur, ambient, visible, icon] = p.as_slice() else {
        return None;
    };
    let n = name.strip_prefix("minecraft:").unwrap_or(name);
    Some(EffectSpec {
        effect: magnetite_data::registries::MOB_EFFECT.id(n)? as i32,
        amplifier: amp.parse().ok()?,
        duration: dur.parse().ok()?,
        ambient: *ambient == "1",
        visible: *visible == "1",
        icon: *icon == "1",
        hidden: None,
    })
}

/// Another entity a write names.
#[derive(Clone, Copy)]
pub(crate) struct Other {
    pub(crate) id: i32,
    pub(crate) uuid: Uuid,
    pub(crate) is_player: bool,
    pub(crate) near: NearEntity,
}

impl Other {
    fn of(e: &GameEntity) -> Self {
        let creative = e
            .player()
            .is_some_and(|p| p.creative || p.game_mode == magnetite_command::GameMode::Spectator);
        Self {
            id: e.id,
            uuid: e.uuid,
            is_player: e.is_player(),
            near: NearEntity {
                id: e.id,
                kind: e.kind.id,
                size: e.size(),
                pos: e.pos,
                alive: e.is_alive(),
                attackable: !creative,
                is_player: e.is_player(),
                love: false,
                adult: !e.is_young(),
            },
        }
    }
}

// Keys whose value names another entity by id.
fn names_other(key: &str) -> bool {
    matches!(
        key,
        "owner" | "bullet_target" | "attached" | "hooked" | "cause"
    )
}

/// One property of an entity. The argument carries what a read needs.
pub(crate) fn read(game: &Game, e: &GameEntity, key: &str, arg: &Prop) -> Option<Prop> {
    match &e.body {
        Body::Item(i) => Some(match key {
            "stack" => Prop::Item(i.stack.clone()),
            "pickup_delay" => long(i.pickup_delay),
            "unlimited" | "will_age" => flag((i.age == NO_AGE) == (key == "unlimited")),
            "item_owner" => text_of_uuid(i.owner),
            "thrower" => text_of_uuid(i.thrower),
            "mob_pickup" => flag(i.mob_pickup),
            "player_pickup" => flag(i.pickup_delay != NEVER),
            "item_health" => long(i.health),
            _ => return None,
        }),
        Body::Orb(o) => Some(match key {
            "xp" => long(o.value),
            "count" => long(o.count),
            "orb_reason" => Prop::Text(o.origin.reason.name().to_owned()),
            "orb_trigger" => text_of_uuid(o.origin.trigger),
            "orb_source" => text_of_uuid(o.origin.source),
            _ => return None,
        }),
        Body::Falling(f) => Some(match key {
            "block_state" => long(f.state),
            "block_entity" => {
                let mut bytes = Vec::new();
                if let Some(c) = &f.block_data {
                    magnetite_nbt::write_network(
                        &mut bytes,
                        Some(&magnetite_nbt::Tag::Compound(c.clone())),
                    );
                }
                Prop::Bytes(bytes)
            }
            "drop_item" => flag(f.drop_item),
            "cancel_drop" => flag(f.cancel_drop),
            "hurt_entities" => flag(f.hurt_entities),
            "damage_per_block" => Prop::Double(f64::from(f.damage_per_distance)),
            "max_damage" => long(f.damage_max),
            "auto_expire" => flag(f.auto_expire),
            _ => return None,
        }),
        Body::Thing(_) => read_thing(game, e, key, arg),
        _ => None,
    }
}

fn read_thing(game: &Game, e: &GameEntity, key: &str, arg: &Prop) -> Option<Prop> {
    let t = e.thing()?;
    let common = match key {
        "owner_id" => Some(long(t.owner.unwrap_or(-1))),
        "owner_uuid" => {
            let live = t.owner.and_then(|o| game.ent(o)).map(|o| o.uuid);
            Some(text_of_uuid(live.or(t.owner_uuid)))
        }
        "owner_player" => Some(flag(t.owner.is_some() && t.owner_is_player)),
        "left_owner" => Some(flag(match e.missile() {
            Some(Missile::Wind(w)) => w.shot.left_owner,
            Some(Missile::Spit(s)) => s.left_owner,
            Some(Missile::Bullet(b)) => b.shot.left_owner,
            _ => t.left_owner(),
        })),
        "shot" => Some(flag(t.api.shot)),
        "can_hit" => Some(flag(can_hit(game, e, arg.int()?))),
        "incendiary" => Some(flag(t.api.incendiary.unwrap_or(hurting(e)))),
        "acceleration" if hurting(e) => Some(vec_text(e.vel)),
        "power" if idle_power(e) => Some(Prop::Double(f64::from(t.api.idle_power.unwrap_or(1.0)))),
        _ => None,
    };
    if common.is_some() {
        return common;
    }
    match &t.kind {
        ThingKind::Arrow {
            in_ground,
            base_damage,
            crit,
            pickup,
            life,
            pierce,
            loyalty,
            dealt,
            weapon,
            ..
        } => Some(match key {
            "damage" => Prop::Double(*base_damage),
            "pierce" => long(*pierce),
            "crit" => flag(*crit),
            "in_ground" => flag(*in_ground),
            "pickup" => long(match pickup {
                Pickup::No => 0,
                Pickup::Yes => 1,
                Pickup::CreativeOnly => 2,
            }),
            "life" => long(*life),
            "weapon" => Prop::Item(weapon.as_deref().cloned().unwrap_or_else(ItemStack::empty)),
            "arrow_item" => Prop::Item(t.arrow_item(e.kind.name)),
            "arrow_potion" => Prop::Text(potion_of(&t.arrow_item(e.kind.name)).unwrap_or_default()),
            "arrow_effects" => {
                let pc = potion_contents(&t.arrow_item(e.kind.name));
                Prop::Text(text_of_effects(&custom_effects(&pc)))
            }
            "arrow_color" => long(meta_int(e, tipped::ID_EFFECT_COLOR.index, -1)),
            "hit_sound" => Prop::Text(t.hit_sound_of(e.kind.name)),
            "glow_ticks" => long(t.api.glow_ticks.unwrap_or(200)),
            "loyalty" => long(*loyalty),
            "dealt" => flag(*dealt),
            "glint" => flag(meta_bool(e, thrown_trident::ID_FOIL.index, false)),
            "from_crossbow" => flag(weapon.as_deref().is_some_and(|w| {
                magnetite_data::registries::ITEM.id("crossbow") == Some(w.item as u32)
            })),
            _ => return None,
        }),
        ThingKind::Thrown(what) => match key {
            "thrown_item" => Some(Prop::Item(
                meta_item(e, thrown::DATA_ITEM_STACK.index)
                    .unwrap_or_else(|| item_named(what.entity_name())),
            )),
            _ => None,
        },
        ThingKind::Fireball { power, skull, .. } => Some(match key {
            "power" => Prop::Double(f64::from(*power)),
            "fireball_item" => Prop::Item(
                meta_item(e, fb::DATA_ITEM_STACK.index)
                    .unwrap_or_else(|| item_named("fire_charge")),
            ),
            "charged" if *skull => flag(meta_bool(e, wither_skull::DATA_DANGEROUS.index, false)),
            _ => return None,
        }),
        ThingKind::Tnt { fuse, power } => Some(match key {
            "fuse" => long(*fuse),
            "power" => Prop::Double(f64::from(*power)),
            "tnt_block" => long(match e.meta.get(primed_tnt::DATA_BLOCK_STATE_ID.index) {
                Some(MetaValue::BlockState(s)) => *s as u32,
                _ => block_default("tnt"),
            }),
            _ => return None,
        }),
        ThingKind::Crystal => Some(match key {
            "beam" => match e.meta.get(end_crystal::DATA_BEAM_TARGET.index) {
                Some(MetaValue::OptionalBlockPos(Some(p))) => {
                    Prop::Text(format!("{},{},{}", p.x, p.y, p.z))
                }
                _ => Prop::Text(String::new()),
            },
            "bottom" => flag(meta_bool(e, end_crystal::DATA_SHOW_BOTTOM.index, true)),
            _ => return None,
        }),
        ThingKind::Lightning => Some(match key {
            "visual" => flag(e.lightning_visual_only()),
            "flashes" => long(t.api.flashes),
            "bolt_life" => long(t.api.life),
            _ => return None,
        }),
        ThingKind::Bobber(b) => Some(match key {
            "hook_state" => long(match b.state {
                BobberState::Flying => 0,
                BobberState::Hooked => 1,
                BobberState::Bobbing => 2,
            }),
            "hooked" => long(b.hooked.map_or(-1, |h| h.id)),
            "open_water" => flag(b.open_water),
            "wait_time" => long(b.wait_time()),
            "bite_time" => long(b.bite_time()),
            "min_wait" => long(b.api.wait.0),
            "max_wait" => long(b.api.wait.1),
            "min_lure" => long(b.api.lure_time.0),
            "max_lure" => long(b.api.lure_time.1),
            "min_angle" => Prop::Double(f64::from(b.api.lure_angle.0)),
            "max_angle" => Prop::Double(f64::from(b.api.lure_angle.1)),
            "apply_lure" => flag(b.api.apply_lure),
            "rain" => flag(b.api.rain_influenced),
            "sky" => flag(b.api.sky_influenced),
            "bite_chance" => Prop::Double(b.api.bite_chance),
            "max_distance" => Prop::Double(f64::from(b.api.max_distance)),
            _ => return None,
        }),
        ThingKind::Static => read_static(e, key),
        ThingKind::Ext(x) => crate::plugin_entity_ext::read_ext(e, x, key),
    }
}

// Displays and interactions keep their state in the synched data.
fn read_static(e: &GameEntity, key: &str) -> Option<Prop> {
    let name = short(e);
    if name == "interaction" {
        return Some(match key {
            "width" => Prop::Double(f64::from(meta_float(e, it::DATA_WIDTH_ID.index, 1.0))),
            "height" => Prop::Double(f64::from(meta_float(e, it::DATA_HEIGHT_ID.index, 1.0))),
            "responsive" => flag(meta_bool(e, it::DATA_RESPONSE_ID.index, false)),
            "last_attack" | "last_use" => {
                let k = if key == "last_attack" {
                    "attack"
                } else {
                    "interaction"
                };
                Prop::Text(interaction_action(e, k).unwrap_or_default())
            }
            _ => return None,
        });
    }
    if !matches!(name, "block_display" | "item_display" | "text_display") {
        return None;
    }
    let f = |i: u8, d: f32| Prop::Double(f64::from(meta_float(e, i, d)));
    Some(match key {
        "transformation" => {
            let v3 = |i: u8, d: [f32; 3]| match e.meta.get(i) {
                Some(MetaValue::Vector3(x, y, z)) => [*x, *y, *z],
                _ => d,
            };
            let q4 = |i: u8| match e.meta.get(i) {
                Some(MetaValue::Quaternion(x, y, z, w)) => [*x, *y, *z, *w],
                _ => [0.0, 0.0, 0.0, 1.0],
            };
            let mut all = Vec::with_capacity(14);
            all.extend(v3(dd::DATA_TRANSLATION_ID.index, [0.0; 3]));
            all.extend(q4(dd::DATA_LEFT_ROTATION_ID.index));
            all.extend(v3(dd::DATA_SCALE_ID.index, [1.0; 3]));
            all.extend(q4(dd::DATA_RIGHT_ROTATION_ID.index));
            Prop::Text(all.iter().map(f32::to_string).collect::<Vec<_>>().join(","))
        }
        "billboard" => long(meta_byte(
            e,
            dd::DATA_BILLBOARD_RENDER_CONSTRAINTS_ID.index,
            0,
        )),
        "brightness" => long(meta_int(e, dd::DATA_BRIGHTNESS_OVERRIDE_ID.index, -1)),
        "width" => f(dd::DATA_WIDTH_ID.index, 0.0),
        "height" => f(dd::DATA_HEIGHT_ID.index, 0.0),
        "glow_color" => long(meta_int(e, dd::DATA_GLOW_COLOR_OVERRIDE_ID.index, -1)),
        "interp_delay" => long(meta_int(
            e,
            dd::DATA_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS_ID.index,
            0,
        )),
        "interp_duration" => long(meta_int(
            e,
            dd::DATA_TRANSFORMATION_INTERPOLATION_DURATION_ID.index,
            0,
        )),
        "teleport_duration" => long(meta_int(
            e,
            dd::DATA_POS_ROT_INTERPOLATION_DURATION_ID.index,
            0,
        )),
        "shadow_radius" => f(dd::DATA_SHADOW_RADIUS_ID.index, 0.0),
        "shadow_strength" => f(dd::DATA_SHADOW_STRENGTH_ID.index, 1.0),
        "view_range" => f(dd::DATA_VIEW_RANGE_ID.index, 1.0),
        "display_block" if name == "block_display" => {
            long(match e.meta.get(bd::DATA_BLOCK_STATE_ID.index) {
                Some(MetaValue::BlockState(s)) => *s,
                _ => 0,
            })
        }
        "display_item" if name == "item_display" => {
            Prop::Item(meta_item(e, idd::DATA_ITEM_STACK_ID.index).unwrap_or_else(ItemStack::empty))
        }
        "item_transform" if name == "item_display" => {
            long(meta_byte(e, idd::DATA_ITEM_DISPLAY_ID.index, 0))
        }
        "text" if name == "text_display" => Prop::Text(match e.meta.get(td::DATA_TEXT_ID.index) {
            Some(MetaValue::Component(c)) => c.to_json().to_string(),
            _ => String::new(),
        }),
        "line_width" if name == "text_display" => {
            long(meta_int(e, td::DATA_LINE_WIDTH_ID.index, 200))
        }
        "background" if name == "text_display" => {
            long(meta_int(e, td::DATA_BACKGROUND_COLOR_ID.index, 0x4000_0000))
        }
        "opacity" if name == "text_display" => {
            long(meta_byte(e, td::DATA_TEXT_OPACITY_ID.index, -1))
        }
        "text_flags" if name == "text_display" => {
            long(meta_byte(e, td::DATA_STYLE_FLAGS_ID.index, 0))
        }
        _ => return None,
    })
}

// The player and time of an interaction action as uuid and tick.
fn interaction_action(e: &GameEntity, key: &str) -> Option<String> {
    use magnetite_nbt::Tag;
    let c = e.nbt_rest.as_ref()?.get(key)?.as_compound()?;
    let n = match c.get("player")? {
        Tag::IntArray(a) if a.len() == 4 => {
            a.iter().fold(0u128, |n, &v| n << 32 | u128::from(v as u32))
        }
        _ => return None,
    };
    let time = c.get("timestamp").and_then(Tag::as_i64).unwrap_or(0);
    Some(format!("{},{}", Uuid::from_u128(n), time))
}

// With the arrow rule for players its owner may not harm.
fn can_hit(game: &Game, e: &GameEntity, target: i32) -> bool {
    let Some(t) = e.thing() else {
        return false;
    };
    let Some(o) = game.ent(target) else {
        return false;
    };
    if !o.is_alive() || o.removed || !magnetite_entity::fireball_hittable(o.kind.id) {
        return false;
    }
    if o.player()
        .is_some_and(|p| p.game_mode == magnetite_command::GameMode::Spectator)
    {
        return false;
    }
    let left = match e.missile() {
        Some(Missile::Wind(w)) => w.shot.left_owner,
        Some(Missile::Spit(s)) => s.left_owner,
        Some(Missile::Bullet(b)) => b.shot.left_owner,
        _ => t.left_owner(),
    };
    let Some(owner) = t.owner else {
        return true;
    };
    let arrow = matches!(t.kind, ThingKind::Arrow { .. });
    if arrow && t.owner_is_player && o.is_player() && owner != target {
        let pvp = game.world.cmd.rules.bool(magnetite_command::rules::id::PVP);
        if !pvp {
            return false;
        }
    }
    // The owner and whoever rides with it are safe until the projectile left them.
    left || !same_vehicle(game, owner, target)
}

fn root(game: &Game, mut id: i32) -> i32 {
    for _ in 0..16 {
        match game.ent(id).and_then(|e| e.vehicle) {
            Some(v) => id = v,
            None => break,
        }
    }
    id
}

fn same_vehicle(game: &Game, a: i32, b: i32) -> bool {
    a == b || root(game, a) == root(game, b)
}

/// What a write may need beyond the entity.
pub(crate) struct Ctx {
    pub(crate) other: Option<Other>,
    pub(crate) players: Vec<(Uuid, i32)>,
}

impl Ctx {
    fn of(game: &Game, key: &str, v: &Prop) -> Self {
        let other = names_other(key)
            .then(|| v.int())
            .flatten()
            .and_then(|o| game.ent(o))
            .map(Other::of);
        Self {
            other,
            players: game
                .views
                .keys()
                .filter_map(|&p| game.ent(p).map(|e| (e.uuid, p)))
                .collect(),
        }
    }
}

// Lets a projectile hit an entity at once. The value names the entity and the place of the hit.
fn hit_now(game: &mut Game, id: i32, v: &Prop) -> Option<Prop> {
    let (target, place) = match v.int() {
        Some(target) => (target, None),
        None => match numbers(v.text()?)?[..] {
            [target, x, y, z] => (target as i32, Some(Vec3::new(x, y, z))),
            _ => return None,
        },
    };
    game.on_entities(&[id, target], |g| {
        let near = |id| g.ent(id).map(|e| Other::of(e).near);
        let who = near(target).or_else(|| g.dragons.near(target))?;
        let owner = g.ent(id)?.thing()?.owner;
        let around = Surroundings::of(g, id)?.with(owner.and_then(near));
        let level = around.level(&g.chunks);
        let mut fx = Vec::new();
        let e = g.entities.get_mut(id)?;
        let done = e.hit_now(&level, who, place.unwrap_or(who.pos), &mut fx);
        let state = e.pub_state();
        if let Some(p) = g.entities.published(id) {
            p.publish(&state);
        }
        g.apply_effects(fx);
        done.then_some(Prop::None)
    })
}

/// Writes one property of an entity. Runs in the main window.
pub(crate) fn apply(game: &mut Game, id: i32, key: &str, v: &Prop) -> Option<Prop> {
    if key == "hit" {
        return hit_now(game, id, v);
    }
    if let Some(done) = crate::plugin_entity_ext::act(game, id, key, v) {
        return done;
    }
    let ctx = Ctx::of(game, key, v);
    let done = apply_to(game.entities.get_mut(id)?, key, v, &ctx);
    if key == "bullet_target" && done.is_some() {
        let target = ctx
            .other
            .map(|o| (o.near.pos, f64::from(o.near.size.height)));
        let level = Settled::new(&game.chunks, game.world_info(), game.tick);
        game.entities.get_mut(id)?.aim_bullet(target, &level);
    }
    done
}

/// Writes one property of an entity that may still wait in the spawn queue.
pub(crate) fn apply_to(e: &mut GameEntity, key: &str, v: &Prop, ctx: &Ctx) -> Option<Prop> {
    match &mut e.body {
        Body::Item(_) => apply_item(e, key, v),
        Body::Orb(o) => {
            match key {
                "xp" => {
                    o.value = v.int()?;
                    let value = o.value;
                    e.meta
                        .set(experience_orb::DATA_VALUE.index, MetaValue::Int(value));
                }
                "count" => o.count = v.int()?.max(1),
                _ => return None,
            }
            Some(Prop::None)
        }
        Body::Falling(f) => {
            match key {
                "block_state" => {
                    let s = v.int()?;
                    magnetite_data::blocks::block_of_state(s as u32)?;
                    f.state = s as u32;
                    f.block_data = None;
                    e.spawn_data = s;
                }
                "block_entity" => {
                    let Prop::Bytes(b) = v else {
                        return None;
                    };
                    let mut r = b.as_slice();
                    f.block_data = match magnetite_nbt::read_network(&mut r) {
                        Ok(Some(magnetite_nbt::Tag::Compound(c))) => Some(c),
                        _ => None,
                    };
                }
                "drop_item" => f.drop_item = v.flag()?,
                "cancel_drop" => f.cancel_drop = v.flag()?,
                "hurt_entities" => f.hurt_entities = v.flag()?,
                "damage_per_block" => {
                    f.damage_per_distance = v.double()? as f32;
                    if f.damage_per_distance > 0.0 {
                        f.hurt_entities = true;
                    }
                }
                "max_damage" => {
                    f.damage_max = v.int()?;
                    if f.damage_max > 0 {
                        f.hurt_entities = true;
                    }
                }
                "auto_expire" => f.auto_expire = v.flag()?,
                _ => return None,
            }
            Some(Prop::None)
        }
        Body::Thing(_) => apply_thing(e, key, v, ctx),
        _ => None,
    }
}

fn apply_item(e: &mut GameEntity, key: &str, v: &Prop) -> Option<Prop> {
    let ticks = e.age as i32;
    if key == "stack" {
        e.set_item_stack(v.item()?);
        return Some(Prop::None);
    }
    let i = e.item_mut()?;
    match key {
        "pickup_delay" => i.pickup_delay = v.int()?.min(NEVER),
        "unlimited" => i.age = if v.flag()? { NO_AGE } else { ticks },
        "will_age" => {
            if !v.flag()? {
                i.age = NO_AGE;
            } else if i.age == NO_AGE {
                i.age = 0;
            }
        }
        "item_owner" => i.owner = uuid_of(v)?,
        "thrower" => i.thrower = uuid_of(v)?,
        "mob_pickup" => i.mob_pickup = v.flag()?,
        "player_pickup" => i.pickup_delay = if v.flag()? { 0 } else { NEVER },
        "item_health" => i.health = v.int()?,
        _ => return None,
    }
    Some(Prop::None)
}

pub(crate) fn set_owner(e: &mut GameEntity, ctx: &Ctx, v: &Prop) -> Option<()> {
    let id = v.int()?;
    let t = e.thing_mut()?;
    match ctx.other.filter(|o| o.id == id && id >= 0) {
        Some(o) => {
            t.owner = Some(o.id);
            t.owner_is_player = o.is_player;
            t.owner_uuid = Some(o.uuid);
        }
        None if id < 0 => {
            t.owner = None;
            t.owner_is_player = false;
            t.owner_uuid = None;
        }
        None => return None,
    }
    Some(())
}

// True for fireballs and wind charges.
fn hurting(e: &GameEntity) -> bool {
    matches!(e.missile(), Some(Missile::Wind(_)))
        || matches!(e.thing().map(|t| &t.kind), Some(ThingKind::Fireball { .. }))
}

// True for a flying charge whose power has no effect.
fn idle_power(e: &GameEntity) -> bool {
    e.kind.name == "minecraft:small_fireball" || matches!(e.missile(), Some(Missile::Wind(_)))
}

fn apply_thing(e: &mut GameEntity, key: &str, v: &Prop, ctx: &Ctx) -> Option<Prop> {
    match key {
        // A new direction keeps the speed.
        "direction" | "acceleration" if hurting(e) => {
            let d = vec_of(v)?;
            e.vel = if key == "direction" && d.length_sqr() > 0.0 {
                d.normalize() * e.vel.length()
            } else {
                d
            };
            e.needs_sync = true;
            e.sync_velocity = true;
            return Some(Prop::None);
        }
        "power" if idle_power(e) => {
            e.thing_mut()?.api.idle_power = Some(v.double()? as f32);
            return Some(Prop::None);
        }
        "owner" => {
            set_owner(e, ctx, v)?;
            if let Some(Ext::Cloud(c)) = e.ext_mut() {
                c.owner = v.int().filter(|o| *o >= 0);
            }
            return Some(Prop::None);
        }
        "owner_uuid" => {
            let u = uuid_of(v)?;
            let online = u.and_then(|u| ctx.players.iter().find(|p| p.0 == u).map(|p| p.1));
            let t = e.thing_mut()?;
            t.owner_uuid = u;
            t.owner = online;
            t.owner_is_player = online.is_some();
            if let Some(Ext::Cloud(c)) = e.ext_mut() {
                c.owner = online;
            }
            return Some(Prop::None);
        }
        "left_owner" => {
            let on = v.flag()?;
            match e.missile_mut() {
                Some(Missile::Wind(w)) => w.shot.left_owner = on,
                Some(Missile::Spit(s)) => s.left_owner = on,
                Some(Missile::Bullet(b)) => b.shot.left_owner = on,
                _ => e.thing_mut()?.api.left_owner = on,
            }
            return Some(Prop::None);
        }
        "shot" => {
            e.thing_mut()?.api.shot = v.flag()?;
            return Some(Prop::None);
        }
        "incendiary" => {
            e.thing_mut()?.api.incendiary = Some(v.flag()?);
            return Some(Prop::None);
        }
        _ => {}
    }
    let kind = e.thing()?.kind.clone();
    match kind {
        ThingKind::Arrow { .. } => apply_arrow(e, key, v),
        ThingKind::Thrown(_) => match key {
            "thrown_item" => {
                e.meta.set(
                    thrown::DATA_ITEM_STACK.index,
                    MetaValue::ItemStack(v.item()?),
                );
                Some(Prop::None)
            }
            _ => None,
        },
        ThingKind::Fireball { skull, .. } => apply_fireball(e, key, v, skull),
        ThingKind::Tnt { .. } => {
            match key {
                "fuse" => {
                    let f = v.int()?;
                    if let ThingKind::Tnt { fuse, .. } = &mut e.thing_mut()?.kind {
                        *fuse = f;
                    }
                    e.meta
                        .set(primed_tnt::DATA_FUSE_ID.index, MetaValue::Int(f));
                }
                "power" => {
                    let p = v.double()? as f32;
                    if let ThingKind::Tnt { power, .. } = &mut e.thing_mut()?.kind {
                        *power = p;
                    }
                }
                "tnt_block" => {
                    let s = v.int()?;
                    magnetite_data::blocks::block_of_state(s as u32)?;
                    e.meta.set(
                        primed_tnt::DATA_BLOCK_STATE_ID.index,
                        MetaValue::BlockState(s),
                    );
                }
                _ => return None,
            }
            Some(Prop::None)
        }
        ThingKind::Crystal => {
            match key {
                "beam" => {
                    let p = match numbers(v.text()?) {
                        Some(n) if n.len() == 3 => Some(BlockPos {
                            x: n[0] as i32,
                            y: n[1] as i32,
                            z: n[2] as i32,
                        }),
                        _ if v.text()?.is_empty() => None,
                        _ => return None,
                    };
                    e.meta.set(
                        end_crystal::DATA_BEAM_TARGET.index,
                        MetaValue::OptionalBlockPos(p),
                    );
                }
                "bottom" => e.meta.set(
                    end_crystal::DATA_SHOW_BOTTOM.index,
                    MetaValue::Boolean(v.flag()?),
                ),
                _ => return None,
            }
            Some(Prop::None)
        }
        ThingKind::Lightning => {
            match key {
                "flashes" => e.thing_mut()?.api.flashes = v.int()?.max(0),
                "bolt_life" => e.thing_mut()?.api.life = v.int()?,
                "cause" => {
                    let o = ctx.other.filter(|o| Some(o.id) == v.int());
                    let t = e.thing_mut()?;
                    t.owner = o.map(|o| o.id);
                    t.owner_is_player = o.is_some_and(|o| o.is_player);
                    t.owner_uuid = o.map(|o| o.uuid);
                }
                _ => return None,
            }
            Some(Prop::None)
        }
        ThingKind::Bobber(_) => apply_bobber(e, key, v, ctx),
        ThingKind::Static => apply_static(e, key, v),
        ThingKind::Ext(_) => crate::plugin_entity_ext::apply_ext(e, key, v, ctx),
    }
}

fn apply_arrow(e: &mut GameEntity, key: &str, v: &Prop) -> Option<Prop> {
    let name = e.kind.name;
    // The potion of a tipped arrow lives in the item it gives back.
    if matches!(key, "arrow_potion" | "arrow_effects" | "arrow_color") {
        let mut item = e.thing()?.arrow_item(name);
        let mut pc = potion_contents(&item);
        match key {
            "arrow_potion" => {
                let p = v.text()?;
                pc.potion = if p.is_empty() {
                    None
                } else {
                    let short = p.strip_prefix("minecraft:").unwrap_or(p);
                    let id = magnetite_data::registries::POTION.id(short)?;
                    Some(magnetite_protocol::types::VarInt(id as i32))
                };
            }
            "arrow_effects" => {
                pc.custom_effects = effects_of_text(v.text()?)?
                    .iter()
                    .map(|s| magnetite_protocol::types::StatusEffectInstance {
                        effect: s.effect,
                        details: magnetite_protocol::types::EffectDetails {
                            amplifier: s.amplifier,
                            duration: s.duration,
                            ambient: s.ambient,
                            show_particles: s.visible,
                            show_icon: s.icon,
                            hidden: None,
                        },
                    })
                    .collect();
            }
            _ => {
                let c = v.int()?;
                pc.custom_color = (c != -1).then_some(c);
            }
        }
        set_potion_contents(&mut item, pc);
        return apply_arrow(e, "arrow_item", &Prop::Item(item));
    }
    match key {
        "arrow_item" => {
            let item = v.item()?;
            let color = (name == "minecraft:arrow").then(|| {
                let specs = crate::vehicles::potions::effects_of(&item);
                match magnetite_entity::item_info::patched(&item, "potion_contents") {
                    Some(_) => crate::vehicles::potions::color_of(&item, &specs),
                    None => -1,
                }
            });
            let t = e.thing_mut()?;
            if let ThingKind::Arrow {
                trident: true,
                weapon,
                ..
            } = &mut t.kind
            {
                *weapon = Some(Box::new(item.clone()));
            }
            t.api.item = Some(item);
            if let Some(c) = color {
                e.meta.set(tipped::ID_EFFECT_COLOR.index, MetaValue::Int(c));
            }
            return Some(Prop::None);
        }
        "hit_sound" => {
            e.thing_mut()?.api.hit_sound = Some(v.text()?.to_owned());
            return Some(Prop::None);
        }
        "glow_ticks" => {
            e.thing_mut()?.api.glow_ticks = Some(v.int()?.max(0));
            return Some(Prop::None);
        }
        "glint" => {
            e.meta
                .set(thrown_trident::ID_FOIL.index, MetaValue::Boolean(v.flag()?));
            return Some(Prop::None);
        }
        _ => {}
    }
    let mut meta = None;
    {
        let ThingKind::Arrow {
            base_damage,
            crit,
            pickup,
            life,
            pierce,
            killed,
            loyalty,
            dealt,
            weapon,
            ..
        } = &mut e.thing_mut()?.kind
        else {
            return None;
        };
        match key {
            "damage" => *base_damage = v.double()?,
            "pierce" => {
                *pierce = v.int()?.clamp(0, 127);
                if *pierce > 0 && killed.is_none() {
                    *killed = Some(Vec::new());
                }
                meta = Some((
                    abstract_arrow::PIERCE_LEVEL.index,
                    MetaValue::Byte(*pierce as i8),
                ));
            }
            "crit" => *crit = v.flag()?,
            "pickup" => {
                *pickup = match v.int()? {
                    0 => Pickup::No,
                    2 => Pickup::CreativeOnly,
                    _ => Pickup::Yes,
                }
            }
            "life" => *life = v.int()?,
            "weapon" => {
                let w = v.item()?;
                *weapon = (!w.is_empty()).then(|| Box::new(w));
            }
            "loyalty" => {
                *loyalty = v.int()?.clamp(0, 127);
                meta = Some((
                    thrown_trident::ID_LOYALTY.index,
                    MetaValue::Byte(*loyalty as i8),
                ));
            }
            "dealt" => *dealt = v.flag()?,
            _ => return None,
        }
    }
    if key == "crit" {
        let on = v.flag()?;
        let b = meta_byte(e, abstract_arrow::ID_FLAGS.index, 0);
        let next = if on { b | 1 } else { b & !1 };
        e.meta
            .set(abstract_arrow::ID_FLAGS.index, MetaValue::Byte(next));
    }
    if let Some((i, m)) = meta {
        e.meta.set(i, m);
    }
    Some(Prop::None)
}

fn apply_fireball(e: &mut GameEntity, key: &str, v: &Prop, skull: bool) -> Option<Prop> {
    match key {
        "power" => {
            let p = v.double()? as f32;
            if let ThingKind::Fireball { power, .. } = &mut e.thing_mut()?.kind {
                *power = p;
            }
        }
        "fireball_item" => e
            .meta
            .set(fb::DATA_ITEM_STACK.index, MetaValue::ItemStack(v.item()?)),
        "charged" if skull => e.meta.set(
            wither_skull::DATA_DANGEROUS.index,
            MetaValue::Boolean(v.flag()?),
        ),
        _ => return None,
    }
    Some(Prop::None)
}

fn apply_bobber(e: &mut GameEntity, key: &str, v: &Prop, ctx: &Ctx) -> Option<Prop> {
    match key {
        "hooked" => {
            let o = ctx.other.filter(|o| Some(o.id) == v.int());
            let item = magnetite_data::entities::by_name("minecraft:item").map(|k| k.id);
            e.hook_entity(o.map(|o| Hooked {
                id: o.id,
                item: Some(o.near.kind) == item,
            }));
            return Some(Prop::None);
        }
        "reset" => {
            e.reset_fishing();
            return Some(Prop::None);
        }
        _ => {}
    }
    let b = e.bobber_data_mut()?;
    match key {
        "wait_time" => b.set_wait_time(v.int()?),
        "bite_time" => b.set_bite_time(v.int()?),
        "min_wait" => b.api.wait.0 = v.int()?,
        "max_wait" => b.api.wait.1 = v.int()?,
        "min_lure" => b.api.lure_time.0 = v.int()?,
        "max_lure" => b.api.lure_time.1 = v.int()?,
        "min_angle" => b.api.lure_angle.0 = v.double()? as f32,
        "max_angle" => b.api.lure_angle.1 = v.double()? as f32,
        "apply_lure" => b.api.apply_lure = v.flag()?,
        "rain" => b.api.rain_influenced = v.flag()?,
        "sky" => b.api.sky_influenced = v.flag()?,
        "bite_chance" => b.api.bite_chance = v.double()?,
        "max_distance" => b.api.max_distance = v.double()? as f32,
        _ => return None,
    }
    Some(Prop::None)
}

fn apply_static(e: &mut GameEntity, key: &str, v: &Prop) -> Option<Prop> {
    let name = short(e);
    if name == "interaction" {
        match key {
            "width" => e.meta.set(
                it::DATA_WIDTH_ID.index,
                MetaValue::Float(v.double()? as f32),
            ),
            "height" => e.meta.set(
                it::DATA_HEIGHT_ID.index,
                MetaValue::Float(v.double()? as f32),
            ),
            "responsive" => e
                .meta
                .set(it::DATA_RESPONSE_ID.index, MetaValue::Boolean(v.flag()?)),
            _ => return None,
        }
        return Some(Prop::None);
    }
    if !matches!(name, "block_display" | "item_display" | "text_display") {
        return None;
    }
    let float = |v: &Prop| v.double().map(|d| MetaValue::Float(d as f32));
    let int = |v: &Prop| v.int().map(MetaValue::Int);
    let (index, value) = match key {
        "transformation" => {
            let n = numbers(v.text()?)?;
            if n.len() != 14 {
                return None;
            }
            let f = |i: usize| n[i] as f32;
            let q = |i: usize| {
                let len =
                    (n[i] * n[i] + n[i + 1] * n[i + 1] + n[i + 2] * n[i + 2] + n[i + 3] * n[i + 3])
                        .sqrt();
                let l = if len < 1.0e-12 { 1.0 } else { len };
                if len < 1.0e-12 {
                    MetaValue::Quaternion(0.0, 0.0, 0.0, 1.0)
                } else {
                    MetaValue::Quaternion(
                        (n[i] / l) as f32,
                        (n[i + 1] / l) as f32,
                        (n[i + 2] / l) as f32,
                        (n[i + 3] / l) as f32,
                    )
                }
            };
            e.meta.set(
                dd::DATA_TRANSLATION_ID.index,
                MetaValue::Vector3(f(0), f(1), f(2)),
            );
            e.meta.set(dd::DATA_LEFT_ROTATION_ID.index, q(3));
            e.meta.set(
                dd::DATA_SCALE_ID.index,
                MetaValue::Vector3(f(7), f(8), f(9)),
            );
            (dd::DATA_RIGHT_ROTATION_ID.index, q(10))
        }
        // A matrix splits into the four parts.
        "matrix" => {
            let n = numbers(v.text()?)?;
            let m: [f64; 16] = n.try_into().ok()?;
            let (t, l, s, r) = magnetite_entity::display_decompose(&m);
            e.meta.set(
                dd::DATA_TRANSLATION_ID.index,
                MetaValue::Vector3(t[0] as f32, t[1] as f32, t[2] as f32),
            );
            e.meta.set(
                dd::DATA_LEFT_ROTATION_ID.index,
                MetaValue::Quaternion(l[0] as f32, l[1] as f32, l[2] as f32, l[3] as f32),
            );
            e.meta.set(
                dd::DATA_SCALE_ID.index,
                MetaValue::Vector3(s[0] as f32, s[1] as f32, s[2] as f32),
            );
            (
                dd::DATA_RIGHT_ROTATION_ID.index,
                MetaValue::Quaternion(r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32),
            )
        }
        "billboard" => (
            dd::DATA_BILLBOARD_RENDER_CONSTRAINTS_ID.index,
            MetaValue::Byte(v.int()?.clamp(0, 3) as i8),
        ),
        "brightness" => (dd::DATA_BRIGHTNESS_OVERRIDE_ID.index, int(v)?),
        "width" => (dd::DATA_WIDTH_ID.index, float(v)?),
        "height" => (dd::DATA_HEIGHT_ID.index, float(v)?),
        "glow_color" => (dd::DATA_GLOW_COLOR_OVERRIDE_ID.index, int(v)?),
        "interp_delay" => (
            dd::DATA_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS_ID.index,
            int(v)?,
        ),
        "interp_duration" => (
            dd::DATA_TRANSFORMATION_INTERPOLATION_DURATION_ID.index,
            int(v)?,
        ),
        "teleport_duration" => (
            dd::DATA_POS_ROT_INTERPOLATION_DURATION_ID.index,
            MetaValue::Int(v.int()?.clamp(0, 59)),
        ),
        "shadow_radius" => (dd::DATA_SHADOW_RADIUS_ID.index, float(v)?),
        "shadow_strength" => (dd::DATA_SHADOW_STRENGTH_ID.index, float(v)?),
        "view_range" => (dd::DATA_VIEW_RANGE_ID.index, float(v)?),
        "display_block" if name == "block_display" => {
            let s = v.int()?;
            magnetite_data::blocks::block_of_state(s as u32)?;
            (bd::DATA_BLOCK_STATE_ID.index, MetaValue::BlockState(s))
        }
        "display_item" if name == "item_display" => (
            idd::DATA_ITEM_STACK_ID.index,
            MetaValue::ItemStack(v.item()?),
        ),
        "item_transform" if name == "item_display" => (
            idd::DATA_ITEM_DISPLAY_ID.index,
            MetaValue::Byte(v.int()?.clamp(0, 9) as i8),
        ),
        "text" if name == "text_display" => {
            let json = v.text()?;
            let c = if json.is_empty() {
                magnetite_text::Component::text("")
            } else {
                magnetite_text::Component::from_json_str(json)
            };
            (td::DATA_TEXT_ID.index, MetaValue::Component(c))
        }
        "line_width" if name == "text_display" => (td::DATA_LINE_WIDTH_ID.index, int(v)?),
        "background" if name == "text_display" => (td::DATA_BACKGROUND_COLOR_ID.index, int(v)?),
        "opacity" if name == "text_display" => (
            td::DATA_TEXT_OPACITY_ID.index,
            MetaValue::Byte(v.int()? as i8),
        ),
        "text_flags" if name == "text_display" => (
            td::DATA_STYLE_FLAGS_ID.index,
            MetaValue::Byte((v.int()? & 0x1f) as i8),
        ),
        _ => return None,
    };
    e.meta.set(index, value);
    // A new delay starts the movement again even when it is the old one.
    if key == "interp_delay" {
        e.meta.touch(index);
    }
    Some(Prop::None)
}

// Reads one property from the live entity or the spawn queue.
fn read_now(host: &crate::host::GameHost, id: i32, key: &str, arg: &Prop) -> Result<Prop, i32> {
    if let Some(Some(found)) = crate::world_access::entity(id, |g, e| read(g, e, key, arg)) {
        return found.ok_or(-1);
    }
    crate::world_access::game(|g| {
        host.ops.lock().pending.iter().find_map(|p| match p {
            Pending::Spawn(_, e) if e.id == id => read(g, e, key, arg),
            _ => None,
        })
    })
    .ok_or(-2)?
    .ok_or(-1)
}

impl crate::host::GameHost {
    /// Reads or writes one property of a non living entity.
    pub(crate) fn thing_state(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let id = r.int().ok_or(-1)?;
        let key = r.str().ok_or(-1)?.to_owned();
        let write = r.int().ok_or(-1)? != 0;
        let v = Prop::read(r).ok_or(-1)?;
        if !write {
            read_now(self, id, &key, &v)?.write(w);
            return Ok(());
        }
        let left = self.left.lock().has(id);
        if key == "hit" && (left || !crate::world_access::free()) {
            // Game code may still work on both entities until the running event ends.
            if !left {
                self.ops.lock().pending.push(Pending::Thing(id, key, v));
            }
            Prop::None.write(w);
            return Ok(());
        }
        let waits = {
            let ops = self.ops.lock();
            let kept = ops.kept.contains(&id);
            let world = key == "hit" || crate::plugin_entity_ext::needs_world(&key, &v);
            // An action finds a waiting entity in the store.
            ops.waits_for(id) && !ops.visiting.contains(&id) && !(kept && world)
        };
        if waits || left {
            // An entity in no world takes plain writes at once.
            let ctx = crate::world_access::game(|g| Ctx::of(g, &key, &v)).ok_or(-2)?;
            let out = self.change_queued(id, |dim, e| {
                crate::plugin_entity_ext::act_queued(e, dim, &key, &v)
                    .unwrap_or_else(|| apply_to(e, &key, &v, &ctx))
            });
            out.flatten().ok_or(-1)?.write(w);
            return Ok(());
        }
        match crate::world_access::game_mut(|g| g.on_entities(&[id], |g| apply(g, id, &key, &v))) {
            Some(Some(out)) => {
                out.write(w);
                Ok(())
            }
            Some(None) => Err(-1),
            None => {
                self.ops.lock().pending.push(Pending::Thing(id, key, v));
                Prop::None.write(w);
                Ok(())
            }
        }
    }

    // Rolls the loot of a container entity first.
    fn open_thing(&self, id: i32) {
        use crate::plugin_entity_ext::{sealed, unpack};
        let queued = {
            let mut ops = self.ops.lock();
            let at = ops
                .pending
                .iter()
                .position(|p| matches!(p, Pending::Spawn(_, e) if e.id == id && sealed(e)));
            at.map(|at| (at, ops.pending.remove(at)))
        };
        // The loot event may call back into the queue.
        if let Some((at, mut p)) = queued {
            if let Pending::Spawn(_, e) = &mut p {
                unpack(e, None);
            }
            let mut ops = self.ops.lock();
            let at = at.min(ops.pending.len());
            ops.pending.insert(at, p);
            return;
        }
        crate::world_access::game_mut(|g| {
            if let Some(e) = g.entities.get_mut(id) {
                unpack(e, None);
            }
        });
    }

    /// The slots of a minecart or boat with a chest.
    pub(crate) fn thing_items(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let id = r.int().ok_or(-1)?;
        let sub = r.int().ok_or(-1)?;
        if sub != 0 {
            self.open_thing(id);
        }
        if sub != 1 {
            let left = self.with_left(id, crate::plugin_entity_ext::container_items);
            let items = crate::world_access::game(|g| match g.ent(id) {
                Some(e) => crate::plugin_entity_ext::container_items(e),
                None if left.is_some() => left.flatten(),
                // A container spawned this tick still waits in the queue.
                None => self.ops.lock().pending.iter().find_map(|p| match p {
                    Pending::Spawn(_, e) if e.id == id => {
                        crate::plugin_entity_ext::container_items(e)
                    }
                    _ => None,
                }),
            })
            .ok_or(-2)?
            .ok_or(-1)?;
            w.int(items.len() as i32);
            for s in &items {
                put_item(w, s);
            }
            return Ok(());
        }
        let slot = r.int().ok_or(-1)?;
        let stack = parse_item(r.bytes().ok_or(-1)?);
        let key = format!("slot_{slot}");
        let v = Prop::Item(stack);
        let ctx = Ctx {
            other: None,
            players: Vec::new(),
        };
        // A container spawned this tick takes its slots at once.
        if let Some(done) = self.change_queued(id, |_, e| apply_to(e, &key, &v, &ctx)) {
            return done.map(|_| ()).ok_or(-1);
        }
        match crate::world_access::game_mut(|g| apply(g, id, &key, &v)) {
            Some(Some(_)) => Ok(()),
            Some(None) => Err(-1),
            None => {
                self.ops.lock().pending.push(Pending::Thing(id, key, v));
                Ok(())
            }
        }
    }
}

/// Applies a queued write in the main window.
pub(crate) fn apply_pending(game: &mut Game, id: i32, key: &str, v: &Prop) {
    let _ = apply(game, id, key, v);
}

/// Effects of a list of effect texts.
pub(crate) fn effects_of_text(s: &str) -> Option<Vec<EffectSpec>> {
    if s.is_empty() {
        return Some(Vec::new());
    }
    s.split(';').map(effect_of).collect()
}

/// Effect texts of a list of effects.
pub(crate) fn text_of_effects(list: &[EffectSpec]) -> String {
    list.iter().map(effect_text).collect::<Vec<_>>().join(";")
}

/// A cloud particle with its options from the plugin text.
pub(crate) fn particle_of(s: &str, color: i32) -> Option<Particle> {
    let mut parts = s.split(',');
    let name = parts.next()?;
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    let kind = magnetite_data::registries::PARTICLE_TYPE.id(short)? as i32;
    let options = match parts.next() {
        None if short == "entity_effect" => ParticleOptions::Color(color),
        None => ParticleOptions::None,
        Some(hex) => {
            let bytes: Option<Vec<u8>> = (0..hex.len() / 2)
                .map(|i| u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok())
                .collect();
            crate::plugins::particle_options(&mut WireReader::new(&bytes?))?
        }
    };
    Some(Particle { kind, options })
}

#[cfg(test)]
#[path = "plugin_things_tests.rs"]
mod tests;

/// The default display block of a minecart kind.
pub(crate) fn default_cart_block(kind: CartKind, fuel: bool) -> u32 {
    match kind {
        CartKind::Rideable => 0,
        CartKind::Chest => magnetite_data::blocks::by_name("chest")
            .and_then(|b| b.state_with(&[("facing", "north")]))
            .unwrap_or_else(|| block_default("chest")),
        CartKind::Furnace => magnetite_data::blocks::by_name("furnace")
            .and_then(|b| {
                b.state_with(&[
                    ("facing", "north"),
                    ("lit", if fuel { "true" } else { "false" }),
                ])
            })
            .unwrap_or_else(|| block_default("furnace")),
        CartKind::Hopper => magnetite_data::blocks::by_name("hopper")
            .and_then(|b| b.state_with(&[("facing", "down")]))
            .unwrap_or_else(|| block_default("hopper")),
        CartKind::Tnt => block_default("tnt"),
        CartKind::Spawner => block_default("spawner"),
        CartKind::CommandBlock => magnetite_data::blocks::by_name("command_block")
            .and_then(|b| b.state_with(&[("facing", "north")]))
            .unwrap_or_else(|| block_default("command_block")),
    }
}

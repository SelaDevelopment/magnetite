// Saved forms of the item components that need registries, sounds or nested records.

use crate::item_info::DYES;
use crate::item_nbt::{drop_defaults, text_from_tag};
use magnetite_data::registries::{BLOCK, ENTITY_TYPE, ITEM, MOB_EFFECT, SOUND_EVENT};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{
    AttackRange, BannerPatternDef, BlocksAttacks, ComponentValue as V, Consumable, ConsumeEffect,
    DamageReduction, Equippable, FuelProperties, Holder, HolderIdSet, InstrumentDef,
    ItemDamageFunction, JukeboxSongDef, KineticCondition, KineticWeapon, MobVisibility,
    PiercingWeapon, ResolvableFloat, ResolvableInt, SignLines, SignText, SoundDef,
    StatusEffectInstance, SwingAnimation, Tool, ToolRule, TrimMaterialDef, TrimPatternDef,
    UseEffects, Weapon,
};
use magnetite_text::Component;

const ANIMATIONS: &[(i32, &str)] = &[
    (0, "none"),
    (1, "eat"),
    (2, "drink"),
    (3, "block"),
    (4, "bow"),
    (5, "trident"),
    (6, "crossbow"),
    (7, "spyglass"),
    (8, "toot_horn"),
    (9, "brush"),
    (10, "bundle"),
    (11, "spear"),
];
const SWINGS: &[(i32, &str)] = &[(0, "none"), (1, "whack"), (2, "stab")];
const SLOTS: &[(i32, &str)] = &[
    (0, "mainhand"),
    (5, "offhand"),
    (1, "feet"),
    (2, "legs"),
    (3, "chest"),
    (4, "head"),
    (6, "body"),
    (7, "saddle"),
];
const RABBITS: &[(i32, &str)] = &[
    (0, "brown"),
    (1, "white"),
    (2, "black"),
    (3, "white_splotched"),
    (4, "gold"),
    (5, "salt"),
    (99, "evil"),
];
const FISH: &[&str] = &[
    "kob",
    "sunstreak",
    "snooper",
    "dasher",
    "brinely",
    "spotty",
    "flopper",
    "stripey",
    "glitter",
    "blockfish",
    "betty",
    "clayfish",
];

#[derive(Clone, Copy)]
pub(crate) enum Reg {
    Block,
    Item,
    Entity,
    Effect,
    Synced(&'static str),
}

fn name_in(r: Reg, id: i32) -> Option<String> {
    let id = u32::try_from(id).ok()?;
    match r {
        Reg::Block => BLOCK.name(id).map(str::to_owned),
        Reg::Item => ITEM.name(id).map(str::to_owned),
        Reg::Entity => ENTITY_TYPE.name(id).map(str::to_owned),
        Reg::Effect => MOB_EFFECT.name(id).map(str::to_owned),
        Reg::Synced(k) => magnetite_data::network::registry(k)?
            .entries
            .get(id as usize)
            .map(|e| e.id.clone()),
    }
}

fn id_in(r: Reg, name: &str) -> Option<i32> {
    let full = if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    };
    match r {
        Reg::Block => BLOCK.id(&full),
        Reg::Item => ITEM.id(&full),
        Reg::Entity => ENTITY_TYPE.id(&full),
        Reg::Effect => MOB_EFFECT.id(&full),
        Reg::Synced(k) => magnetite_data::network::registry(k)?.id_of(&full),
    }
    .map(|v| v as i32)
}

pub(crate) fn set_to_nbt(s: &HolderIdSet, r: Reg) -> Option<Tag> {
    Some(match s {
        HolderIdSet::Tag(t) => Tag::String(format!("#{}", t.trim_start_matches('#'))),
        HolderIdSet::Ids(ids) => {
            let names: Option<Vec<String>> = ids.iter().map(|&i| name_in(r, i)).collect();
            let names = names?;
            if names.len() == 1 {
                Tag::String(names.into_iter().next()?)
            } else {
                Tag::List(names.into_iter().map(Tag::String).collect())
            }
        }
    })
}

pub(crate) fn set_from_nbt(t: &Tag, r: Reg) -> Option<HolderIdSet> {
    match t {
        Tag::String(s) => match s.strip_prefix('#') {
            Some(tag) => Some(HolderIdSet::Tag(tag.to_owned())),
            None => Some(HolderIdSet::Ids(vec![id_in(r, s)?])),
        },
        Tag::List(l) => Some(HolderIdSet::Ids(
            l.iter().filter_map(|e| id_in(r, e.as_str()?)).collect(),
        )),
        _ => None,
    }
}

fn opt_set(c: &mut Compound, key: &str, s: &Option<HolderIdSet>, r: Reg) {
    if let Some(t) = s.as_ref().and_then(|s| set_to_nbt(s, r)) {
        c.insert(key.into(), t);
    }
}

fn set_field(c: &Compound, key: &str, r: Reg) -> Option<HolderIdSet> {
    c.get(key).and_then(|t| set_from_nbt(t, r))
}

fn sound_to_nbt(h: &Holder<SoundDef>) -> Option<Tag> {
    Some(match h {
        Holder::Reference(id) => Tag::String(SOUND_EVENT.name(*id as u32)?.into()),
        Holder::Direct(d) => {
            let mut c = Compound::new();
            c.insert("sound_id".into(), Tag::String(d.id.clone()));
            if let Some(r) = d.fixed_range {
                c.insert("range".into(), Tag::Float(r));
            }
            Tag::Compound(c)
        }
    })
}

fn sound_from_nbt(t: &Tag) -> Option<Holder<SoundDef>> {
    match t {
        Tag::String(s) => SOUND_EVENT.id(s).map(|i| Holder::Reference(i as i32)),
        Tag::Compound(c) => Some(Holder::Direct(SoundDef {
            id: c.get("sound_id")?.as_str()?.to_owned(),
            fixed_range: c.get("range").and_then(f32_of),
        })),
        _ => None,
    }
}

// A sound field that may be left out.
fn optional_sound(c: &Compound, key: &str) -> Option<Option<Holder<SoundDef>>> {
    match c.get(key) {
        Some(t) => sound_from_nbt(t).map(Some),
        None => Some(None),
    }
}

fn opt_sound(c: &mut Compound, key: &str, s: &Option<Holder<SoundDef>>) {
    if let Some(t) = s.as_ref().and_then(sound_to_nbt) {
        c.insert(key.into(), t);
    }
}

fn f32_of(t: &Tag) -> Option<f32> {
    match t {
        Tag::Float(f) => Some(*f),
        Tag::Double(d) => Some(*d as f32),
        o => o.as_i64().map(|v| v as f32),
    }
}

fn i32_of(c: &Compound, k: &str) -> Option<i32> {
    c.get(k)?.as_i64().map(|v| v as i32)
}

fn flag(c: &Compound, k: &str, d: bool) -> bool {
    c.get(k).and_then(Tag::as_i64).map_or(d, |v| v != 0)
}

fn float(c: &Compound, k: &str, d: f32) -> f32 {
    c.get(k).and_then(f32_of).unwrap_or(d)
}

fn pairs(v: Vec<(&str, Tag)>) -> Compound {
    v.into_iter().map(|(k, t)| (k.to_owned(), t)).collect()
}

fn enum_name(table: &[(i32, &str)], id: i32) -> Option<Tag> {
    table
        .iter()
        .find(|(i, _)| *i == id)
        .map(|(_, n)| Tag::from(*n))
}

fn enum_id(table: &[(i32, &str)], t: &Tag) -> Option<i32> {
    let s = t.as_str()?;
    table.iter().find(|(_, n)| *n == s).map(|(i, _)| *i)
}

fn effect_to_nbt(e: &StatusEffectInstance) -> Option<Tag> {
    crate::item_nbt::effect_to_nbt(e)
}

fn consume_to_nbt(e: &ConsumeEffect) -> Option<Tag> {
    let mut c = Compound::new();
    match e {
        ConsumeEffect::ApplyEffects {
            effects,
            probability,
        } => {
            c.insert("type".into(), Tag::from("minecraft:apply_effects"));
            c.insert(
                "effects".into(),
                Tag::List(effects.iter().filter_map(effect_to_nbt).collect()),
            );
            c.insert("probability".into(), Tag::Float(*probability));
        }
        ConsumeEffect::RemoveEffects(s) => {
            c.insert("type".into(), Tag::from("minecraft:remove_effects"));
            c.insert("effects".into(), set_to_nbt(s, Reg::Effect)?);
        }
        ConsumeEffect::ClearAllEffects => {
            c.insert("type".into(), Tag::from("minecraft:clear_all_effects"));
        }
        ConsumeEffect::TeleportRandomly {
            diameter,
            directional_particles,
        } => {
            c.insert("type".into(), Tag::from("minecraft:teleport_randomly"));
            c.insert("diameter".into(), Tag::Float(*diameter));
            c.insert(
                "directional_particles".into(),
                Tag::from(*directional_particles),
            );
        }
        ConsumeEffect::PlaySound(s) => {
            c.insert("type".into(), Tag::from("minecraft:play_sound"));
            c.insert("sound".into(), sound_to_nbt(s)?);
        }
    }
    drop_defaults(
        &mut c,
        &[
            ("probability", Tag::Float(1.0)),
            ("diameter", Tag::Float(16.0)),
            ("directional_particles", Tag::from(true)),
        ],
    );
    Some(Tag::Compound(c))
}

fn consume_from_nbt(t: &Tag) -> Option<ConsumeEffect> {
    let c = t.as_compound()?;
    let kind = c.get("type")?.as_str()?.trim_start_matches("minecraft:");
    Some(match kind {
        "apply_effects" => ConsumeEffect::ApplyEffects {
            effects: match c.get("effects") {
                Some(Tag::List(l)) => l
                    .iter()
                    .filter_map(crate::item_nbt::effect_from_nbt)
                    .collect(),
                _ => Vec::new(),
            },
            probability: float(c, "probability", 1.0),
        },
        "remove_effects" => ConsumeEffect::RemoveEffects(set_field(c, "effects", Reg::Effect)?),
        "clear_all_effects" => ConsumeEffect::ClearAllEffects,
        "teleport_randomly" => ConsumeEffect::TeleportRandomly {
            diameter: float(c, "diameter", 16.0),
            directional_particles: flag(c, "directional_particles", true),
        },
        "play_sound" => ConsumeEffect::PlaySound(sound_from_nbt(c.get("sound")?)?),
        _ => return None,
    })
}

fn consumes_to_nbt(l: &[ConsumeEffect]) -> Tag {
    Tag::List(l.iter().filter_map(consume_to_nbt).collect())
}

fn consumes_from_nbt(t: Option<&Tag>) -> Vec<ConsumeEffect> {
    match t {
        Some(Tag::List(l)) => l.iter().filter_map(consume_from_nbt).collect(),
        _ => Vec::new(),
    }
}

fn condition_to_nbt(k: &Option<KineticCondition>, key: &str, c: &mut Compound) {
    if let Some(k) = k {
        let mut fields = pairs(vec![
            ("max_duration_ticks", Tag::Int(k.max_duration_ticks)),
            ("min_speed", Tag::Float(k.min_speed)),
            ("min_relative_speed", Tag::Float(k.min_relative_speed)),
        ]);
        let still = Tag::Float(0.0);
        drop_defaults(
            &mut fields,
            &[("min_speed", still.clone()), ("min_relative_speed", still)],
        );
        c.insert(key.into(), Tag::Compound(fields));
    }
}

fn condition_from_nbt(c: &Compound, key: &str) -> Option<KineticCondition> {
    let k = c.get(key)?.as_compound()?;
    Some(KineticCondition {
        max_duration_ticks: i32_of(k, "max_duration_ticks")?,
        min_speed: float(k, "min_speed", 0.0),
        min_relative_speed: float(k, "min_relative_speed", 0.0),
    })
}

fn lines_to_nbt(l: &SignLines) -> Tag {
    Tag::List(l.0.iter().map(Component::to_nbt).collect())
}

fn lines_from_nbt(t: &Tag) -> Option<SignLines> {
    let Tag::List(l) = t else { return None };
    if l.len() != 4 {
        return None;
    }
    let c: Vec<Component> = l.iter().map(text_from_tag).collect();
    Some(SignLines(c.try_into().ok()?))
}

/// Saved form of a component that stores a plain id.
pub(crate) fn int_to_nbt(n: &str, i: i32) -> Option<Tag> {
    Some(match n {
        "villager_food" => Tag::Compound(pairs(vec![("nutrition", Tag::Int(i))])),
        "damage_type" => Tag::String(name_in(Reg::Synced("minecraft:damage_type"), i)?),
        "block_transformer" => Tag::String(name_in(Reg::Synced("minecraft:block_transformer"), i)?),
        "provides_pottery_pattern" => {
            Tag::String(name_in(Reg::Synced("minecraft:decorated_pot_pattern"), i)?)
        }
        "rabbit/variant" => enum_name(RABBITS, i)?,
        "tropical_fish/pattern" => {
            let (base, index) = (i & 255, (i >> 8) & 255);
            let at = (base * 6 + index) as usize;
            if !(0..=1).contains(&base) || index > 5 {
                return None;
            }
            Tag::from(*FISH.get(at)?)
        }
        _ => return None,
    })
}

/// Reads a plain id component saved by int_to_nbt.
pub(crate) fn int_from_nbt(n: &str, t: &Tag) -> Option<V> {
    Some(V::VarInt(match n {
        "villager_food" => i32_of(t.as_compound()?, "nutrition")?,
        "damage_type" => id_in(Reg::Synced("minecraft:damage_type"), t.as_str()?)?,
        "block_transformer" => id_in(Reg::Synced("minecraft:block_transformer"), t.as_str()?)?,
        "provides_pottery_pattern" => {
            id_in(Reg::Synced("minecraft:decorated_pot_pattern"), t.as_str()?)?
        }
        "rabbit/variant" => enum_id(RABBITS, t)?,
        "tropical_fish/pattern" => {
            let at = FISH.iter().position(|f| Some(*f) == t.as_str())? as i32;
            (at / 6) | ((at % 6) << 8)
        }
        _ => return None,
    }))
}

// The fields each component leaves out when they hold these values.
fn defaults(n: &str) -> Vec<(&'static str, Tag)> {
    let (yes, no, zero) = (Tag::from(true), Tag::from(false), Tag::Float(0.0));
    let none = Tag::List(Vec::new());
    match n {
        "tool" => vec![
            ("default_mining_speed", Tag::Float(1.0)),
            ("damage_per_block", Tag::Int(1)),
            ("can_destroy_blocks_in_creative", yes),
        ],
        "weapon" => vec![
            ("item_damage_per_attack", Tag::Int(1)),
            ("disable_blocking_for_seconds", zero),
        ],
        "attack_range" => vec![
            ("min_reach", zero.clone()),
            ("max_reach", Tag::Float(3.0)),
            ("min_creative_reach", zero),
            ("max_creative_reach", Tag::Float(5.0)),
            ("hitbox_margin", Tag::Float(0.3)),
            ("mob_factor", Tag::Float(1.0)),
        ],
        "equippable" => vec![
            ("dispensable", yes.clone()),
            ("swappable", yes.clone()),
            ("damage_on_hurt", yes),
            ("equip_on_interact", no.clone()),
            ("can_be_sheared", no),
        ],
        "consumable" => vec![
            ("consume_seconds", Tag::Float(1.6)),
            ("animation", Tag::from("eat")),
            ("has_consume_particles", yes),
            ("on_consume_effects", none),
        ],
        "death_protection" => vec![("death_effects", none)],
        "blocks_attacks" => vec![
            ("block_delay_seconds", zero.clone()),
            ("disable_cooldown_scale", Tag::Float(1.0)),
            (
                "damage_reductions",
                Tag::List(vec![Tag::Compound(pairs(vec![
                    ("base", zero.clone()),
                    ("factor", Tag::Float(1.0)),
                ]))]),
            ),
            (
                "item_damage",
                Tag::Compound(pairs(vec![
                    ("threshold", Tag::Float(1.0)),
                    ("base", zero),
                    ("factor", Tag::Float(1.0)),
                ])),
            ),
        ],
        "piercing_weapon" => vec![("deals_knockback", yes), ("dismounts", no)],
        "kinetic_weapon" => vec![
            ("contact_cooldown_ticks", Tag::Int(10)),
            ("delay_ticks", Tag::Int(0)),
            ("forward_movement", zero),
            ("damage_multiplier", Tag::Float(1.0)),
        ],
        "swing_animation" => vec![("type", Tag::from("whack")), ("duration", Tag::Int(6))],
        "use_effects" => vec![
            ("can_sprint", no),
            ("interact_vibrations", yes),
            ("speed_multiplier", Tag::Float(0.2)),
        ],
        _ => Vec::new(),
    }
}

/// Saved form of the remaining component values.
pub(crate) fn to_nbt(n: &str, v: &V) -> Option<Tag> {
    let mut c = Compound::new();
    match v {
        V::Tool(t) => {
            let rules = t
                .rules
                .iter()
                .map(|r| {
                    let mut rc = Compound::new();
                    rc.insert("blocks".into(), set_to_nbt(&r.blocks, Reg::Block)?);
                    if let Some(s) = r.speed {
                        rc.insert("speed".into(), Tag::Float(s));
                    }
                    if let Some(d) = r.correct_for_drops {
                        rc.insert("correct_for_drops".into(), Tag::from(d));
                    }
                    Some(Tag::Compound(rc))
                })
                .collect::<Option<Vec<_>>>()?;
            c.insert("rules".into(), Tag::List(rules));
            c.insert(
                "default_mining_speed".into(),
                Tag::Float(t.default_mining_speed),
            );
            c.insert("damage_per_block".into(), Tag::Int(t.damage_per_block));
            c.insert(
                "can_destroy_blocks_in_creative".into(),
                Tag::from(t.can_destroy_blocks_in_creative),
            );
        }
        V::Weapon(w) => {
            c.insert(
                "item_damage_per_attack".into(),
                Tag::Int(w.item_damage_per_attack),
            );
            c.insert(
                "disable_blocking_for_seconds".into(),
                Tag::Float(w.disable_blocking_for_seconds),
            );
        }
        V::AttackRange(a) => {
            for (k, f) in [
                ("min_reach", a.min_reach),
                ("max_reach", a.max_reach),
                ("min_creative_reach", a.min_creative_reach),
                ("max_creative_reach", a.max_creative_reach),
                ("hitbox_margin", a.hitbox_margin),
                ("mob_factor", a.mob_factor),
            ] {
                c.insert(k.into(), Tag::Float(f));
            }
        }
        V::Equippable(e) => {
            c.insert("slot".into(), enum_name(SLOTS, e.slot)?);
            if let Some(s) = &e.equip_sound {
                c.insert("equip_sound".into(), sound_to_nbt(s)?);
            }
            if let Some(a) = &e.asset_id {
                c.insert("asset_id".into(), Tag::String(a.clone()));
            }
            if let Some(o) = &e.camera_overlay {
                c.insert("camera_overlay".into(), Tag::String(o.clone()));
            }
            opt_set(&mut c, "allowed_entities", &e.allowed_entities, Reg::Entity);
            c.insert("dispensable".into(), Tag::from(e.dispensable));
            c.insert("swappable".into(), Tag::from(e.swappable));
            c.insert("damage_on_hurt".into(), Tag::from(e.damage_on_hurt));
            c.insert("equip_on_interact".into(), Tag::from(e.equip_on_interact));
            c.insert("can_be_sheared".into(), Tag::from(e.can_be_sheared));
            if let Some(s) = &e.shearing_sound {
                c.insert("shearing_sound".into(), sound_to_nbt(s)?);
            }
        }
        V::Consumable(k) => {
            c.insert("consume_seconds".into(), Tag::Float(k.consume_seconds));
            c.insert("animation".into(), enum_name(ANIMATIONS, k.animation)?);
            if let Some(s) = &k.sound {
                c.insert("sound".into(), sound_to_nbt(s)?);
            }
            c.insert(
                "has_consume_particles".into(),
                Tag::from(k.has_consume_particles),
            );
            c.insert("on_consume_effects".into(), consumes_to_nbt(&k.effects));
        }
        V::DeathProtection(l) => {
            c.insert("death_effects".into(), consumes_to_nbt(l));
        }
        V::BlocksAttacks(b) => {
            c.insert(
                "block_delay_seconds".into(),
                Tag::Float(b.block_delay_seconds),
            );
            c.insert(
                "disable_cooldown_scale".into(),
                Tag::Float(b.disable_cooldown_scale),
            );
            let reductions = b
                .damage_reductions
                .iter()
                .map(|d| {
                    let mut dc = Compound::new();
                    if d.horizontal_blocking_angle != 90.0 {
                        dc.insert(
                            "horizontal_blocking_angle".into(),
                            Tag::Float(d.horizontal_blocking_angle),
                        );
                    }
                    opt_set(
                        &mut dc,
                        "type",
                        &d.damage_types,
                        Reg::Synced("minecraft:damage_type"),
                    );
                    dc.insert("base".into(), Tag::Float(d.base));
                    dc.insert("factor".into(), Tag::Float(d.factor));
                    Tag::Compound(dc)
                })
                .collect();
            c.insert("damage_reductions".into(), Tag::List(reductions));
            c.insert(
                "item_damage".into(),
                Tag::Compound(pairs(vec![
                    ("threshold", Tag::Float(b.item_damage.threshold)),
                    ("base", Tag::Float(b.item_damage.base)),
                    ("factor", Tag::Float(b.item_damage.factor)),
                ])),
            );
            opt_set(
                &mut c,
                "bypassed_by",
                &b.bypassed_by,
                Reg::Synced("minecraft:damage_type"),
            );
            opt_sound(&mut c, "block_sound", &b.block_sound);
            opt_sound(&mut c, "disabled_sound", &b.disable_sound);
        }
        V::PiercingWeapon(p) => {
            c.insert("deals_knockback".into(), Tag::from(p.deals_knockback));
            c.insert("dismounts".into(), Tag::from(p.dismounts));
            opt_sound(&mut c, "sound", &p.sound);
            opt_sound(&mut c, "hit_sound", &p.hit_sound);
        }
        V::KineticWeapon(k) => {
            c.insert(
                "contact_cooldown_ticks".into(),
                Tag::Int(k.contact_cooldown_ticks),
            );
            c.insert("delay_ticks".into(), Tag::Int(k.delay_ticks));
            condition_to_nbt(&k.dismount_conditions, "dismount_conditions", &mut c);
            condition_to_nbt(&k.knockback_conditions, "knockback_conditions", &mut c);
            condition_to_nbt(&k.damage_conditions, "damage_conditions", &mut c);
            c.insert("forward_movement".into(), Tag::Float(k.forward_movement));
            c.insert("damage_multiplier".into(), Tag::Float(k.damage_multiplier));
            opt_sound(&mut c, "sound", &k.sound);
            opt_sound(&mut c, "hit_sound", &k.hit_sound);
        }
        V::Swing(s) => {
            c.insert("type".into(), enum_name(SWINGS, s.kind)?);
            c.insert("duration".into(), Tag::Int(s.duration));
        }
        V::UseEffects(u) => {
            c.insert("can_sprint".into(), Tag::from(u.can_sprint));
            c.insert(
                "interact_vibrations".into(),
                Tag::from(u.interact_vibrations),
            );
            c.insert("speed_multiplier".into(), Tag::Float(u.speed_multiplier));
        }
        V::MobVisibility(m) => {
            c.insert(
                "targeting_entity_types".into(),
                set_to_nbt(&m.entity_types, Reg::Entity)?,
            );
            c.insert("visibility".into(), Tag::Float(m.visibility));
        }
        V::Fuel(f) => {
            let amount = if n == "brewing_fuel" {
                "uses"
            } else {
                "burn_time"
            };
            c.insert(amount.into(), resolvable_int(&f.amount));
            c.insert(
                "speed_multiplier".into(),
                resolvable_float(&f.speed_multiplier),
            );
        }
        V::ResolvableInt(r) => {
            c.insert("layers".into(), resolvable_int(r));
        }
        V::HolderSet(s) => match n {
            "damage_resistant" => {
                c.insert(
                    "types".into(),
                    set_to_nbt(s, Reg::Synced("minecraft:damage_type"))?,
                );
            }
            "repairable" => {
                c.insert("items".into(), set_to_nbt(s, Reg::Item)?);
            }
            _ => return set_to_nbt(s, Reg::Synced("minecraft:banner_pattern")),
        },
        V::Sound(s) => return sound_to_nbt(s),
        V::PaintingVariant(h) => match h {
            Holder::Reference(i) => {
                return Some(Tag::String(name_in(
                    Reg::Synced("minecraft:painting_variant"),
                    *i,
                )?));
            }
            Holder::Direct(_) => return None,
        },
        V::Sign(s) => {
            c.insert("messages".into(), lines_to_nbt(&s.messages));
            if let Some(f) = &s.filtered {
                c.insert("filtered_messages".into(), lines_to_nbt(f));
            }
            c.insert(
                "color".into(),
                Tag::from(*DYES.get(usize::try_from(s.color).ok()?)?),
            );
            c.insert("has_glowing_text".into(), Tag::from(s.glowing));
        }
        _ => return None,
    }
    drop_defaults(&mut c, &defaults(n));
    Some(Tag::Compound(c))
}

fn resolvable_int(r: &ResolvableInt) -> Tag {
    match r {
        ResolvableInt::Constant(i) => Tag::Int(*i),
        ResolvableInt::Reference(s) => Tag::String(s.clone()),
    }
}

fn resolvable_float(r: &ResolvableFloat) -> Tag {
    match r {
        ResolvableFloat::Constant(f) => Tag::Float(*f),
        ResolvableFloat::Reference(s) => Tag::String(s.clone()),
    }
}

fn int_field(t: &Tag) -> Option<ResolvableInt> {
    match t {
        Tag::String(s) => Some(ResolvableInt::Reference(s.clone())),
        o => o.as_i64().map(|v| ResolvableInt::Constant(v as i32)),
    }
}

fn float_field(t: &Tag) -> Option<ResolvableFloat> {
    match t {
        Tag::String(s) => Some(ResolvableFloat::Reference(s.clone())),
        o => f32_of(o).map(ResolvableFloat::Constant),
    }
}

fn opt_sound_field(c: &Compound, key: &str) -> Option<Holder<SoundDef>> {
    c.get(key).and_then(sound_from_nbt)
}

/// Reads the remaining component values from their saved form.
pub(crate) fn from_nbt(n: &str, t: &Tag) -> Option<V> {
    if let Some(v) = int_from_nbt(n, t) {
        return Some(v);
    }
    let c = t.as_compound();
    Some(match n {
        "tool" => {
            let c = c?;
            let Some(Tag::List(rules)) = c.get("rules") else {
                return None;
            };
            V::Tool(Tool {
                rules: rules
                    .iter()
                    .filter_map(|r| {
                        let r = r.as_compound()?;
                        Some(ToolRule {
                            blocks: set_field(r, "blocks", Reg::Block)?,
                            speed: r.get("speed").and_then(f32_of),
                            correct_for_drops: r
                                .get("correct_for_drops")
                                .and_then(Tag::as_i64)
                                .map(|v| v != 0),
                        })
                    })
                    .collect(),
                default_mining_speed: float(c, "default_mining_speed", 1.0),
                damage_per_block: i32_of(c, "damage_per_block").unwrap_or(1),
                can_destroy_blocks_in_creative: flag(c, "can_destroy_blocks_in_creative", true),
            })
        }
        "weapon" => {
            let c = c?;
            V::Weapon(Weapon {
                item_damage_per_attack: i32_of(c, "item_damage_per_attack").unwrap_or(1),
                disable_blocking_for_seconds: float(c, "disable_blocking_for_seconds", 0.0),
            })
        }
        "attack_range" => {
            let c = c?;
            V::AttackRange(AttackRange {
                min_reach: float(c, "min_reach", 0.0),
                max_reach: float(c, "max_reach", 3.0),
                min_creative_reach: float(c, "min_creative_reach", 0.0),
                max_creative_reach: float(c, "max_creative_reach", 5.0),
                hitbox_margin: float(c, "hitbox_margin", 0.3),
                mob_factor: float(c, "mob_factor", 1.0),
            })
        }
        "equippable" => {
            let c = c?;
            V::Equippable(Equippable {
                slot: enum_id(SLOTS, c.get("slot")?)?,
                equip_sound: optional_sound(c, "equip_sound")?,
                asset_id: c.get("asset_id").and_then(Tag::as_str).map(str::to_owned),
                camera_overlay: c
                    .get("camera_overlay")
                    .and_then(Tag::as_str)
                    .map(str::to_owned),
                allowed_entities: set_field(c, "allowed_entities", Reg::Entity),
                dispensable: flag(c, "dispensable", true),
                swappable: flag(c, "swappable", true),
                damage_on_hurt: flag(c, "damage_on_hurt", true),
                equip_on_interact: flag(c, "equip_on_interact", false),
                can_be_sheared: flag(c, "can_be_sheared", false),
                shearing_sound: optional_sound(c, "shearing_sound")?,
            })
        }
        "consumable" => {
            let c = c?;
            V::Consumable(Consumable {
                consume_seconds: float(c, "consume_seconds", 1.6),
                animation: c
                    .get("animation")
                    .and_then(|a| enum_id(ANIMATIONS, a))
                    .unwrap_or(1),
                sound: optional_sound(c, "sound")?,
                has_consume_particles: flag(c, "has_consume_particles", true),
                effects: consumes_from_nbt(c.get("on_consume_effects")),
            })
        }
        "death_protection" => V::DeathProtection(consumes_from_nbt(c?.get("death_effects"))),
        "blocks_attacks" => {
            let c = c?;
            let reductions = match c.get("damage_reductions") {
                Some(Tag::List(l)) => l
                    .iter()
                    .filter_map(|d| {
                        let d = d.as_compound()?;
                        Some(DamageReduction {
                            horizontal_blocking_angle: float(d, "horizontal_blocking_angle", 90.0),
                            damage_types: set_field(
                                d,
                                "type",
                                Reg::Synced("minecraft:damage_type"),
                            ),
                            base: float(d, "base", 0.0),
                            factor: float(d, "factor", 1.0),
                        })
                    })
                    .collect(),
                _ => vec![DamageReduction {
                    horizontal_blocking_angle: 90.0,
                    damage_types: None,
                    base: 0.0,
                    factor: 1.0,
                }],
            };
            let item_damage = match c.get("item_damage").and_then(Tag::as_compound) {
                Some(d) => ItemDamageFunction {
                    threshold: float(d, "threshold", 1.0),
                    base: float(d, "base", 0.0),
                    factor: float(d, "factor", 1.0),
                },
                None => ItemDamageFunction {
                    threshold: 1.0,
                    base: 0.0,
                    factor: 1.0,
                },
            };
            V::BlocksAttacks(BlocksAttacks {
                block_delay_seconds: float(c, "block_delay_seconds", 0.0),
                disable_cooldown_scale: float(c, "disable_cooldown_scale", 1.0),
                damage_reductions: reductions,
                item_damage,
                bypassed_by: set_field(c, "bypassed_by", Reg::Synced("minecraft:damage_type")),
                block_sound: opt_sound_field(c, "block_sound"),
                disable_sound: opt_sound_field(c, "disabled_sound"),
            })
        }
        "piercing_weapon" => {
            let c = c?;
            V::PiercingWeapon(PiercingWeapon {
                deals_knockback: flag(c, "deals_knockback", true),
                dismounts: flag(c, "dismounts", false),
                sound: opt_sound_field(c, "sound"),
                hit_sound: opt_sound_field(c, "hit_sound"),
            })
        }
        "kinetic_weapon" => {
            let c = c?;
            V::KineticWeapon(KineticWeapon {
                contact_cooldown_ticks: i32_of(c, "contact_cooldown_ticks").unwrap_or(10),
                delay_ticks: i32_of(c, "delay_ticks").unwrap_or(0),
                dismount_conditions: condition_from_nbt(c, "dismount_conditions"),
                knockback_conditions: condition_from_nbt(c, "knockback_conditions"),
                damage_conditions: condition_from_nbt(c, "damage_conditions"),
                forward_movement: float(c, "forward_movement", 0.0),
                damage_multiplier: float(c, "damage_multiplier", 1.0),
                sound: opt_sound_field(c, "sound"),
                hit_sound: opt_sound_field(c, "hit_sound"),
            })
        }
        "attack_animation" | "interact_animation" => {
            let c = c?;
            V::Swing(SwingAnimation {
                kind: c.get("type").and_then(|t| enum_id(SWINGS, t)).unwrap_or(1),
                duration: i32_of(c, "duration").unwrap_or(6),
            })
        }
        "use_effects" => {
            let c = c?;
            V::UseEffects(UseEffects {
                can_sprint: flag(c, "can_sprint", false),
                interact_vibrations: flag(c, "interact_vibrations", true),
                speed_multiplier: float(c, "speed_multiplier", 0.2),
            })
        }
        "mob_visibility" => {
            let c = c?;
            V::MobVisibility(MobVisibility {
                entity_types: set_field(c, "targeting_entity_types", Reg::Entity)?,
                visibility: float(c, "visibility", 1.0),
            })
        }
        "cooking_fuel" | "brewing_fuel" => {
            let c = c?;
            let key = if n == "brewing_fuel" {
                "uses"
            } else {
                "burn_time"
            };
            V::Fuel(FuelProperties {
                amount: int_field(c.get(key)?)?,
                speed_multiplier: float_field(c.get("speed_multiplier")?)?,
            })
        }
        "compostable" => V::ResolvableInt(int_field(c?.get("layers")?)?),
        "damage_resistant" => V::HolderSet(set_field(
            c?,
            "types",
            Reg::Synced("minecraft:damage_type"),
        )?),
        "repairable" => V::HolderSet(set_field(c?, "items", Reg::Item)?),
        "provides_banner_patterns" => {
            V::HolderSet(set_from_nbt(t, Reg::Synced("minecraft:banner_pattern"))?)
        }
        "break_sound" => V::Sound(sound_from_nbt(t)?),
        "painting/variant" => V::PaintingVariant(Holder::Reference(id_in(
            Reg::Synced("minecraft:painting_variant"),
            t.as_str()?,
        )?)),
        "sign_text_front" | "sign_text_back" => {
            let c = c?;
            V::Sign(Box::new(SignText {
                messages: lines_from_nbt(c.get("messages")?)?,
                filtered: c.get("filtered_messages").and_then(lines_from_nbt),
                color: c
                    .get("color")
                    .and_then(Tag::as_str)
                    .and_then(|s| DYES.iter().position(|d| *d == s))
                    .unwrap_or(15) as i32,
                glowing: flag(c, "has_glowing_text", false),
            }))
        }
        _ => return None,
    })
}

/// Saved form of an instrument written inline.
pub(crate) fn instrument_to_nbt(d: &InstrumentDef) -> Option<Tag> {
    Some(Tag::Compound(pairs(vec![
        ("sound_event", sound_to_nbt(&d.sound)?),
        ("use_duration", Tag::Float(d.use_duration)),
        ("range", Tag::Float(d.range)),
        ("durability_damage", Tag::Int(d.durability_damage)),
        ("description", d.description.to_nbt()),
    ])))
}

/// Reads an inline instrument.
pub(crate) fn instrument_from_nbt(c: &Compound) -> Option<InstrumentDef> {
    Some(InstrumentDef {
        sound: sound_from_nbt(c.get("sound_event")?)?,
        use_duration: float(c, "use_duration", 0.0),
        range: float(c, "range", 1.0),
        durability_damage: i32_of(c, "durability_damage").unwrap_or(0),
        description: text_from_tag(c.get("description")?),
    })
}

/// Saved form of a jukebox song written inline.
pub(crate) fn song_to_nbt(d: &JukeboxSongDef) -> Option<Tag> {
    Some(Tag::Compound(pairs(vec![
        ("sound_event", sound_to_nbt(&d.sound)?),
        ("description", d.description.to_nbt()),
        ("length_in_seconds", Tag::Float(d.length_in_seconds)),
        ("comparator_output", Tag::Int(d.comparator_output)),
    ])))
}

/// Reads an inline jukebox song. None when its length or signal is out of range.
pub(crate) fn song_from_nbt(c: &Compound) -> Option<JukeboxSongDef> {
    let length_in_seconds = float(c, "length_in_seconds", 0.0);
    let comparator_output = i32_of(c, "comparator_output")?;
    if length_in_seconds <= 0.0 || !(0..=15).contains(&comparator_output) {
        return None;
    }
    Some(JukeboxSongDef {
        sound: sound_from_nbt(c.get("sound_event")?)?,
        description: text_from_tag(c.get("description")?),
        length_in_seconds,
        comparator_output,
    })
}

/// Saved form of an inline trim material.
pub(crate) fn material_to_nbt(d: &TrimMaterialDef) -> Tag {
    Tag::Compound(pairs(vec![
        ("palette_id", Tag::String(d.palette.clone())),
        ("description", d.description.to_nbt()),
    ]))
}

/// Reads an inline trim material.
pub(crate) fn material_from_nbt(c: &Compound) -> Option<TrimMaterialDef> {
    Some(TrimMaterialDef {
        palette: c.get("palette_id")?.as_str()?.to_owned(),
        description: text_from_tag(c.get("description")?),
    })
}

/// Saved form of an inline trim pattern.
pub(crate) fn pattern_to_nbt(d: &TrimPatternDef) -> Tag {
    Tag::Compound(pairs(vec![
        ("asset_id", Tag::String(d.asset.clone())),
        ("description", d.description.to_nbt()),
        ("decal", Tag::from(d.decal)),
    ]))
}

/// Reads an inline trim pattern.
pub(crate) fn pattern_from_nbt(c: &Compound) -> Option<TrimPatternDef> {
    Some(TrimPatternDef {
        asset: c.get("asset_id")?.as_str()?.to_owned(),
        description: text_from_tag(c.get("description")?),
        decal: flag(c, "decal", false),
    })
}

/// Saved form of an inline banner pattern.
pub(crate) fn banner_to_nbt(d: &BannerPatternDef) -> Tag {
    Tag::Compound(pairs(vec![
        ("asset_id", Tag::String(d.asset.clone())),
        ("translation_key", Tag::String(d.translation_key.clone())),
    ]))
}

/// Reads an inline banner pattern.
pub(crate) fn banner_from_nbt(c: &Compound) -> Option<BannerPatternDef> {
    Some(BannerPatternDef {
        asset: c.get("asset_id")?.as_str()?.to_owned(),
        translation_key: c.get("translation_key")?.as_str()?.to_owned(),
    })
}

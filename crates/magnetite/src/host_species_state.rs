// Species properties whose live state is a field of the mob logic.

use super::Val;
use super::table::{pos_of, pos_text, put_tag, tag, tag_uuid, uuid_tag};
use crate::game::GameEntity;
use magnetite_data::entity_data as ed;
use magnetite_entity::mob::dolphin::Treasure;
use magnetite_entity::mob::kinds::Behaviour;
use magnetite_entity::mob::villager::GossipType;
use magnetite_nbt::Tag;
use magnetite_protocol::types::MetaValue;

/// Pose ids of the entity pose slot.
const STANDING: i32 = 0;
const SITTING: i32 = 10;

fn kind(e: &GameEntity) -> &'static str {
    e.kind.name.trim_start_matches("minecraft:")
}

fn bool_val(b: bool) -> Val {
    Val::Long(i64::from(b))
}

fn meta_bool(e: &GameEntity, slot: u8) -> bool {
    matches!(e.meta.get(slot), Some(MetaValue::Boolean(true)))
}

fn meta_byte(e: &GameEntity, slot: u8) -> i8 {
    match e.meta.get(slot) {
        Some(MetaValue::Byte(b)) => *b,
        _ => 0,
    }
}

fn meta_long(e: &GameEntity, slot: u8) -> i64 {
    match e.meta.get(slot) {
        Some(MetaValue::Long(l)) => *l,
        _ => -1,
    }
}

fn set_bit(e: &mut GameEntity, slot: u8, bit: i8, on: bool) {
    let cur = meta_byte(e, slot);
    e.meta.set(
        slot,
        MetaValue::Byte(if on { cur | bit } else { cur & !bit }),
    );
}

// Mobs whose baby flag never changes on its own.
fn never_grows(name: &str) -> bool {
    matches!(name, "piglin" | "zoglin") || super::table::ZOMBIES.contains(&name)
}

// What a bee does.
fn bee_mut(e: &mut GameEntity) -> Option<&mut magnetite_entity::mob::bee::BeeState> {
    Some(e.mob_mut()?.x.bee.get_or_insert_with(Box::default))
}

// The slot of the anger end time of a neutral mob that shows its anger.
fn anger_slot(name: &str) -> Option<u8> {
    match name {
        "wolf" => Some(ed::wolf::DATA_ANGER_END_TIME.index),
        "bee" => Some(ed::bee::DATA_ANGER_END_TIME.index),
        _ => None,
    }
}

fn anger_end(e: &GameEntity, name: &str) -> i64 {
    match anger_slot(name) {
        Some(slot) => meta_long(e, slot),
        None => e.anger().map_or(-1, |a| a.end),
    }
}

fn gossip_name(g: GossipType) -> &'static str {
    match g {
        GossipType::MajorNegative => "major_negative",
        GossipType::MinorNegative => "minor_negative",
        GossipType::MinorPositive => "minor_positive",
        GossipType::MajorPositive => "major_positive",
        GossipType::Trading => "trading",
    }
}

fn gossip_of(s: &str) -> Option<GossipType> {
    Some(match s {
        "major_negative" => GossipType::MajorNegative,
        "minor_negative" => GossipType::MinorNegative,
        "minor_positive" => GossipType::MinorPositive,
        "major_positive" => GossipType::MajorPositive,
        "trading" => GossipType::Trading,
        _ => return None,
    })
}

// The gossip a villager or zombie villager keeps.
fn gossips(e: &GameEntity) -> Option<&magnetite_entity::mob::villager::Gossips> {
    let m = e.mob()?;
    match kind(e) {
        "zombie_villager" => m.x.zombie_villager.as_deref().map(|z| &z.gossips),
        _ => m.x.trading.as_deref().map(|t| &t.gossips),
    }
}

fn gossips_mut(e: &mut GameEntity) -> Option<&mut magnetite_entity::mob::villager::Gossips> {
    let zombie = kind(e) == "zombie_villager";
    let m = e.mob_mut()?;
    if zombie {
        m.x.zombie_villager.as_deref_mut().map(|z| &mut z.gossips)
    } else {
        m.x.trading.as_deref_mut().map(|t| &mut t.gossips)
    }
}

// Gossip entries as uuid,kind,value records split by semicolons.
fn gossip_text(g: &magnetite_entity::mob::villager::Gossips) -> String {
    g.entries
        .iter()
        .map(|(u, k, v)| format!("{u},{},{v}", gossip_name(*k)))
        .collect::<Vec<_>>()
        .join(";")
}

fn gossip_entries(s: &str) -> Option<Vec<(uuid::Uuid, GossipType, i32)>> {
    let mut out = Vec::new();
    for rec in s.split(';').filter(|r| !r.is_empty()) {
        let mut parts = rec.split(',');
        let u = uuid::Uuid::parse_str(parts.next()?).ok()?;
        let k = gossip_of(parts.next()?)?;
        let v: i32 = parts.next()?.parse().ok()?;
        if v != 0 {
            out.push((u, k, v));
        }
    }
    Some(out)
}

// True for the conversion of a drowning zombie or freezing skeleton.
fn conversion(name: &str, key: &str) -> bool {
    matches!(
        (key, name),
        (
            "drowned_conversion",
            "zombie" | "husk" | "frostbite" | "zombie_villager" | "zombified_piglin" | "drowned"
        ) | ("stray_conversion", "skeleton")
    )
}

// True for the freezing conversion of a zombie, husk or drowned.
fn frost(name: &str, key: &str) -> Option<bool> {
    if !matches!(name, "zombie" | "husk" | "drowned") {
        return None;
    }
    match key {
        "frostbite_conversion" => Some(true),
        "freezing_time" => Some(false),
        _ => None,
    }
}

// The affliction counter of the conversion code by property name.
fn affliction(name: &str, key: &str) -> bool {
    matches!(
        (key, name),
        (
            "in_water_time",
            "zombie" | "husk" | "drowned" | "frostbite" | "zombie_villager" | "zombified_piglin"
        ) | ("powder_snow_time", "skeleton")
            | ("time_in_overworld", "piglin" | "piglin_brute" | "hoglin")
    )
}

fn behaviour_mut(e: &mut GameEntity) -> Option<&mut Behaviour> {
    e.mob_mut()?.x.behaviour.as_deref_mut()
}

// Vanilla Wolf getTailAngle in radians.
fn tail_angle(e: &GameEntity, now: i64) -> f64 {
    let angry = meta_long(e, ed::wolf::DATA_ANGER_END_TIME.index) > now;
    let tame = meta_byte(e, ed::tamable_animal::DATA_FLAGS_ID.index) & 4 != 0;
    if angry {
        1.539_380_4
    } else if tame {
        let (hp, max) = e.mob().map_or((20.0, 20.0), |m| (m.health, m.max_health));
        f64::from((0.55 - (max - hp) * 0.02) * std::f32::consts::PI)
    } else {
        f64::from(std::f32::consts::PI / 5.0)
    }
}

/// Reads a property kept in the mob logic.
pub(super) fn read(e: &GameEntity, key: &str, now: i64) -> Option<Val> {
    let name = kind(e);
    let m = e.mob();
    if let Some(memory) = key.strip_prefix(super::memory::PREFIX) {
        return super::memory::read(e, memory);
    }
    if let Some(link) = super::herd::read(e, key) {
        return Some(link);
    }
    if let Some(item) = key.strip_prefix("breed_item:") {
        let item = item.strip_prefix("minecraft:").unwrap_or(item);
        return Some(bool_val(magnetite_entity::mob::feed::is_food(name, item)));
    }
    if conversion(name, key) {
        return Some(Val::Long(i64::from(e.tracker_conversion().unwrap_or(-1))));
    }
    match frost(name, key) {
        Some(true) => return Some(Val::Long(i64::from(e.frost_conversion().unwrap_or(-1)))),
        Some(false) => return Some(Val::Long(i64::from(e.frost_time().unwrap_or(0)))),
        None => {}
    }
    if affliction(name, key) {
        return Some(Val::Long(i64::from(e.affliction_time().unwrap_or(0))));
    }
    Some(match key {
        "age" if never_grows(name) => Val::Long(if e.is_young() { -1 } else { 0 }),
        "age" if name == "tadpole" => Val::Long(i64::from(e.tadpole_age()?)),
        "age" if magnetite_entity::mob::nbt::saves_age(name) => Val::Long(i64::from(m?.x.age)),
        "age_locked" if name == "tadpole" => bool_val(meta_bool(e, ed::tadpole::AGE_LOCKED.index)),
        "age_locked" if magnetite_entity::mob::nbt::saves_age(name) => {
            bool_val(meta_bool(e, ed::ageable_mob::AGE_LOCKED.index))
        }
        "more_carrot_ticks" if name == "rabbit" => Val::Long(i64::from(e.more_carrot_ticks()?)),
        "love_ticks" => Val::Long(i64::from(m?.x.love)),
        "love_cause" => Val::Text(
            tag(e, "LoveCause")
                .and_then(tag_uuid)
                .map_or_else(String::new, |u| u.to_string()),
        ),
        "saddle" if matches!(name, "pig" | "strider") => {
            bool_val(!e.equipment(magnetite_entity::mob::equip::SADDLE).is_empty())
        }
        "boost_ticks" if matches!(name, "pig" | "strider") => {
            Val::Long(i64::from(m?.x.boost.map_or(0, |b| b.1)))
        }
        "boost_current" if matches!(name, "pig" | "strider") => {
            Val::Long(i64::from(m?.x.boost.map_or(0, |b| b.0)))
        }
        "wet" if name == "wolf" => bool_val(e.shake_state().is_some_and(|s| s.wet)),
        "tail_angle" if name == "wolf" => Val::Double(tail_angle(e, now)),
        "dashing" if matches!(name, "camel" | "camel_husk") => {
            bool_val(meta_bool(e, ed::camel::DASH.index))
        }
        "sitting" if matches!(name, "camel" | "camel_husk") => bool_val(e.camel_sitting()),
        "trap" if name == "skeleton_horse" => bool_val(e.is_horse_trap()),
        "trap_time" if name == "skeleton_horse" => {
            Val::Long(i64::from(m?.x.horse.as_ref().map_or(0, |h| h.trap_time)))
        }
        "restocks_today" if name == "villager" => {
            Val::Long(i64::from(m?.x.villager.as_ref()?.restocks_today))
        }
        "despawn_delay" if name == "wandering_trader" => {
            Val::Long(i64::from(m?.x.trading.as_ref()?.despawn_delay))
        }
        "wander_target" if name == "wandering_trader" => {
            pos_text(m?.x.trading.as_ref()?.wander_target)
        }
        "gossips" if matches!(name, "villager" | "zombie_villager") => {
            Val::Text(gossip_text(gossips(e)?))
        }
        "trading_player" if matches!(name, "villager" | "wandering_trader") => {
            Val::Long(i64::from(e.trading_player().unwrap_or(-1)))
        }
        "arms_raised" => bool_val(meta_byte(e, ed::mob::DATA_MOB_FLAGS_ID.index) & 4 != 0),
        "burn_in_day" => bool_val(e.burns_in_daylight()),
        "cure_time" if name == "zombie_villager" => Val::Long(i64::from(
            m?.x.zombie_villager.as_ref().map_or(-1, |z| z.conversion),
        )),
        "cure_player" if name == "zombie_villager" => Val::Text(
            m?.x.zombie_villager
                .as_ref()
                .and_then(|z| z.starter)
                .map_or_else(String::new, |u| u.to_string()),
        ),
        "anger" if matches!(name, "bee" | "zombified_piglin" | "wolf") => {
            Val::Long((anger_end(e, name) - now).max(0))
        }
        "angry" if name == "zombified_piglin" => bool_val(anger_end(e, name) > now),
        "has_stung" if name == "bee" => {
            bool_val(meta_byte(e, ed::bee::DATA_FLAGS_ID.index) & 4 != 0)
        }
        "nectar" if name == "bee" => bool_val(m?.x.bee.as_ref().is_some_and(|b| b.nectar())),
        "hive" if name == "bee" => pos_text(m?.x.bee.as_ref().and_then(|b| b.places().0)),
        "flower" if name == "bee" => pos_text(m?.x.bee.as_ref().and_then(|b| b.places().1)),
        "rolling" if name == "bee" => bool_val(meta_byte(e, ed::bee::DATA_FLAGS_ID.index) & 2 != 0),
        "time_since_sting" if name == "bee" => {
            Val::Long(i64::from(m?.x.bee.as_ref().map_or(0, |b| b.since_sting())))
        }
        "cannot_enter_hive_ticks" if name == "bee" => {
            Val::Long(i64::from(m?.x.bee.as_ref().map_or(0, |b| b.barred())))
        }
        "ticks_since_pollination" if name == "bee" => {
            Val::Long(i64::from(m?.x.bee.as_ref().map_or(0, |b| b.dry())))
        }
        "crops_grown" if name == "bee" => {
            Val::Long(i64::from(m?.x.bee.as_ref().map_or(0, |b| b.crops())))
        }
        "rolling_override" if name == "bee" => Val::Long(
            m?.x.bee
                .as_ref()
                .and_then(|b| b.rolls())
                .map_or(-1, i64::from),
        ),
        "fly_target" if name == "bat" => pos_text(e.bat_target()),
        "laser_ticks" => Val::Long(i64::from(e.laser_ticks()?)),
        "ticks_outside_raid" if super::table::RAIDERS.contains(&name) => {
            Val::Long(i64::from(m?.x.outside_raid))
        }
        "igniter" if name == "creeper" => Val::Long(i64::from(m?.x.igniter.unwrap_or(-1))),
        "portals" if name == "wither" => bool_val(e.plugin_state().is_some_and(|p| p.portals)),
        "drinks_potion" | "drinks_milk" if name == "wandering_trader" => {
            bool_val(!m?.x.trading.as_deref()?.refuses[usize::from(key == "drinks_milk")])
        }
        "playing_dead" if name == "axolotl" => {
            bool_val(meta_bool(e, ed::axolotl::DATA_PLAYING_DEAD.index))
        }
        "dancing" if name == "allay" => bool_val(e.allay_dancing()),
        "jukebox" if name == "allay" => pos_text(m?.x.allay.as_ref().and_then(|a| a.jukebox)),
        "duplication_cooldown" if name == "allay" => {
            Val::Long(m?.x.allay.as_ref().map_or(0, |a| a.duplication_cooldown))
        }
        "has_egg" if name == "turtle" => bool_val(e.has_egg()),
        "home" if name == "turtle" => pos_text(e.home_state().map(|h| h.pos)),
        "treasure" if name == "dolphin" => pos_text(match m?.x.treasure {
            Treasure::At(p) => Some(p),
            _ => None,
        }),
        "going_home" if name == "turtle" => bool_val(e.home_state().is_some_and(|h| h.going_home)),
        "attack_ticks" | "stun_ticks" | "roar_ticks" if name == "ravager" => {
            let s = e.stun_state()?;
            Val::Long(i64::from(match key {
                "attack_ticks" => s.attack,
                "stun_ticks" => s.stunned,
                _ => s.roar,
            }))
        }
        "spell" if matches!(name, "evoker" | "illusioner") => Val::Long(i64::from(meta_byte(
            e,
            ed::spellcaster_illager::DATA_SPELL_CASTING_ID.index,
        ))),
        "wololo" if name == "evoker" => Val::Long(i64::from(
            m?.x.caster.as_ref().and_then(|c| c.wololo).unwrap_or(-1),
        )),
        "drink_ticks" if name == "witch" => {
            Val::Long(i64::from(m?.x.caster.as_ref().map_or(0, |c| c.drinking)))
        }
        "egg_lay_time" if name == "chicken" => Val::Long(i64::from(e.egg_time())),
        "life_ticks" if name == "vex" => Val::Long(i64::from(
            m?.x.caster.as_ref().and_then(|c| c.life).unwrap_or(-1),
        )),
        "summoner" if name == "vex" => Val::Long(i64::from(m?.x.owner.unwrap_or(-1))),
        "peek" if name == "shulker" => {
            Val::Long(i64::from(meta_byte(e, ed::shulker::DATA_PEEK_ID.index)))
        }
        "invul" if name == "wither" => {
            Val::Long(i64::from(m?.x.boss.as_ref().map_or(0, |b| b.invul)))
        }
        "phase" if name == "ender_dragon" => Val::Long(e.dragon().map_or(0, |d| d.phase() as i64)),
        "death_ticks" if name == "ender_dragon" => Val::Long(i64::from(e.dragon()?.death_ticks())),
        "podium" if name == "ender_dragon" => pos_text(Some(e.dragon()?.podium())),
        "parts" if name == "ender_dragon" => {
            let at = e.dragon()?.parts().copied();
            let at = at.unwrap_or([e.pos; magnetite_entity::mob::PARTS]);
            Val::Text(at.map(|p| format!("{},{},{}", p.x, p.y, p.z)).join(";"))
        }
        "state" if name == "armadillo" => Val::Long(i64::from(e.armadillo_state())),
        "state" if name == "sniffer" => Val::Long(i64::from(e.sniffer_state())),
        "explored" if name == "sniffer" => Val::Text(
            e.sniffer_brain()
                .map(|b| {
                    b.explored
                        .iter()
                        .map(|(p, d)| format!("{},{},{},{d}", p[0], p[1], p[2]))
                        .collect::<Vec<_>>()
                        .join(";")
                })
                .unwrap_or_default(),
        ),
        "weather" if name == "copper_golem" => Val::Long(i64::from(e.golem_weather())),
        "golem_state" if name == "copper_golem" => Val::Long(
            match e.meta.get(ed::copper_golem::COPPER_GOLEM_STATE.index) {
                Some(MetaValue::CopperGolemState(s)) => i64::from(*s),
                _ => 0,
            },
        ),
        "next_weather" if name == "copper_golem" => {
            Val::Long(e.golem_state().map_or(-1, |g| g.next_weather_age))
        }
        "stand_disabled" if name == "armor_stand" => Val::Long(i64::from(e.stand_disabled())),
        "ready_to_shear" => bool_val(crate::dispense_entity::ready_for_shearing(e)),
        "can_explode" if name == "sulfur_cube" => bool_val(e.sulfur_can_explode()),
        "stew_effects" if name == "mooshroom" => Val::Text(stew_text(tag(e, "stew_effects"))),
        _ => return None,
    })
}

// Suspicious stew effects as id,duration records split by semicolons.
fn stew_text(t: Option<&Tag>) -> String {
    let Some(Tag::List(list)) = t else {
        return String::new();
    };
    list.iter()
        .filter_map(|t| {
            let c = t.as_compound()?;
            let id = c.get("id")?.as_str()?;
            let duration = c.get("duration").and_then(Tag::as_i64).unwrap_or(160);
            Some(format!("{id},{duration}"))
        })
        .collect::<Vec<_>>()
        .join(";")
}

// The saved stew effects.
fn stew_tag(s: &str) -> Option<Option<Tag>> {
    let mut list = Vec::new();
    for rec in s.split(';').filter(|r| !r.is_empty()) {
        let (id, duration) = rec.rsplit_once(',')?;
        let effect = id.strip_prefix("minecraft:").unwrap_or(id);
        magnetite_data::registries::MOB_EFFECT.id(effect)?;
        let mut c = magnetite_nbt::Compound::new();
        c.insert(
            "id".into(),
            Tag::from(format!("minecraft:{effect}").as_str()),
        );
        c.insert("duration".into(), Tag::Int(duration.parse().ok()?));
        list.push(Tag::Compound(c));
    }
    Some((!list.is_empty()).then_some(Tag::List(list)))
}

// Explored spots of a sniffer as x,y,z,dimension records.
fn explored_of(s: &str) -> Option<Vec<([i32; 3], u8)>> {
    let mut out = Vec::new();
    for rec in s.split(';').filter(|r| !r.is_empty()) {
        let n: Vec<i32> = rec
            .split(',')
            .map(|p| p.trim().parse::<i32>())
            .collect::<Result<_, _>>()
            .ok()?;
        if n.len() != 4 {
            return None;
        }
        out.push(([n[0], n[1], n[2]], u8::try_from(n[3]).ok()?));
    }
    Some(out)
}

/// Writes a property kept in the mob logic.
pub(super) fn write(e: &mut GameEntity, key: &str, v: &Val, now: i64) -> Option<()> {
    let name = kind(e);
    if let Some(memory) = key.strip_prefix(super::memory::PREFIX) {
        return super::memory::write(e, memory, v);
    }
    if conversion(name, key) {
        // Minus one stops it.
        return e.start_tracker_conversion(v.int()?).then_some(());
    }
    if affliction(name, key) {
        return e.set_affliction_time(v.int()?).then_some(());
    }
    match frost(name, key) {
        Some(true) => return e.start_frost_conversion(v.int()?).then_some(()),
        Some(false) => return e.set_frost_time(v.int()?).then_some(()),
        None => {}
    }
    match key {
        "age" if name == "tadpole" => {
            // An old enough tadpole grows into a frog.
            let mut fx = Vec::new();
            e.set_tadpole_age(v.int()?, &mut fx);
            super::FX.with(|f| f.borrow_mut().extend(fx));
        }
        "age" if never_grows(name) || magnetite_entity::mob::nbt::saves_age(name) => {
            e.mob()?;
            e.apply_age(v.int()?);
        }
        "age_locked" if name == "tadpole" => e
            .meta
            .set(ed::tadpole::AGE_LOCKED.index, MetaValue::Boolean(v.flag()?)),
        "age_locked" if magnetite_entity::mob::nbt::saves_age(name) => e.meta.set(
            ed::ageable_mob::AGE_LOCKED.index,
            MetaValue::Boolean(v.flag()?),
        ),
        "more_carrot_ticks" if name == "rabbit" => {
            e.set_more_carrot_ticks(v.int()?).then_some(())?;
        }
        "love_ticks" => e.mob_mut()?.x.love = v.int()?.max(0),
        "love_cause" => {
            let s = v.text()?;
            let t = if s.is_empty() {
                None
            } else {
                Some(uuid_tag(uuid::Uuid::parse_str(s).ok()?))
            };
            put_tag(e, "LoveCause", t);
        }
        "saddle" if matches!(name, "pig" | "strider") => {
            let item = if v.flag()? {
                let id = magnetite_data::registries::ITEM.id("saddle")? as i32;
                magnetite_protocol::types::ItemStack::new(id, 1)
            } else {
                magnetite_protocol::types::ItemStack::empty()
            };
            e.set_equipment(magnetite_entity::mob::equip::SADDLE, item);
        }
        "boost_ticks" if matches!(name, "pig" | "strider") => {
            // The boost starts over.
            let t = v.int()?;
            if t < 0 {
                return None;
            }
            let slot = if name == "pig" {
                ed::pig::DATA_BOOST_TIME.index
            } else {
                ed::strider::DATA_BOOST_TIME.index
            };
            e.mob_mut()?.x.boost = (t > 0).then_some((0, t));
            e.meta.set(slot, MetaValue::Int(t));
        }
        "boost_current" if matches!(name, "pig" | "strider") => {
            let t = v.int()?;
            let b = e.mob_mut()?.x.boost.as_mut()?;
            if !(0..=b.1).contains(&t) {
                return None;
            }
            b.0 = t;
        }
        "wet" if name == "wolf" => {
            let on = v.flag()?;
            if let Some(Behaviour::Wolf(s)) = behaviour_mut(e) {
                s.wet = on;
                if !on {
                    s.shaking = false;
                    s.anim = 0.0;
                    s.anim_o = 0.0;
                }
            }
        }
        "dashing" if matches!(name, "camel" | "camel_husk") => {
            let on = v.flag()?;
            if let Some(c) = e.mob_mut()?.x.camel.as_deref_mut() {
                c.dashing = on;
            }
            e.meta.set(ed::camel::DASH.index, MetaValue::Boolean(on));
        }
        "sitting" if matches!(name, "camel" | "camel_husk") => {
            // The pose tick is negative while it sits.
            let sit = v.flag()?;
            if sit != e.camel_sitting() {
                let pose = if sit { SITTING } else { STANDING };
                e.take_pose(pose);
                e.meta.set(
                    ed::camel::LAST_POSE_CHANGE_TICK.index,
                    MetaValue::Long(if sit { -now } else { now }),
                );
            }
        }
        "time_since_sting" if name == "bee" => {
            bee_mut(e)?.set_since_sting(v.int()?.max(0));
        }
        "cannot_enter_hive_ticks" if name == "bee" => bee_mut(e)?.set_barred(v.int()?),
        "ticks_since_pollination" if name == "bee" => bee_mut(e)?.set_dry(v.int()?),
        "crops_grown" if name == "bee" => bee_mut(e)?.set_crops(v.int()?),
        "rolling_override" if name == "bee" => {
            let on = v.int()?;
            bee_mut(e)?.set_rolls((on >= 0).then_some(on != 0));
        }
        "fly_target" if name == "bat" => e.set_bat_target(pos_of(v)?),
        "laser_ticks" => e.set_laser_ticks(v.int()?)?,
        "ticks_outside_raid" if super::table::RAIDERS.contains(&name) => {
            e.mob_mut()?.x.outside_raid = v.int().filter(|&t| t >= 0)?;
        }
        "igniter" if name == "creeper" => {
            e.mob_mut()?.x.igniter = v.int().filter(|&id| id >= 0);
        }
        "portals" if name == "wither" => e.plugin_state_mut().portals = v.flag()?,
        "drinks_potion" | "drinks_milk" if name == "wandering_trader" => {
            let t = e.mob_mut()?.x.trading.as_deref_mut()?;
            t.refuses[usize::from(key == "drinks_milk")] = !v.flag()?;
        }
        "trap" if name == "skeleton_horse" => e.set_horse_trap(v.flag()?),
        "trap_time" if name == "skeleton_horse" => {
            let t = v.int()?;
            e.mob_mut()?
                .x
                .horse
                .get_or_insert_with(Box::default)
                .trap_time = t;
        }
        "restocks_today" if name == "villager" => {
            e.mob_mut()?.x.villager.as_deref_mut()?.restocks_today = v.int()?
        }
        "despawn_delay" if name == "wandering_trader" => {
            e.mob_mut()?.x.trading.as_deref_mut()?.despawn_delay = v.int()?.max(0)
        }
        "wander_target" if name == "wandering_trader" => {
            e.mob_mut()?.x.trading.as_deref_mut()?.wander_target = pos_of(v)?
        }
        "gossips" if matches!(name, "villager" | "zombie_villager") => {
            let entries = gossip_entries(v.text()?)?;
            gossips_mut(e)?.entries = entries;
        }
        "arms_raised" => {
            let on = v.flag()?;
            e.mob_mut()?.x.aggressive = on;
            let slot = ed::mob::DATA_MOB_FLAGS_ID.index;
            set_bit(e, slot, 4, on);
        }
        "burn_in_day" => e.mob_mut()?.x.sun_sensitive = Some(v.flag()?),
        "cure_time" | "cure_time_quiet" if name == "zombie_villager" => {
            let t = v.int()?;
            if t < 0 {
                // A negative time stops the cure and forgets the curer.
                e.mob()?.x.zombie_villager.as_ref()?;
                e.stop_curing();
            } else {
                let starter = e.mob()?.x.zombie_villager.as_ref()?.starter;
                let mut fx = Vec::new();
                e.start_converting(starter, t, &mut fx);
                if key == "cure_time_quiet" {
                    fx.clear();
                }
                super::FX.with(|f| f.borrow_mut().extend(fx));
            }
        }
        "cure_player" if name == "zombie_villager" => {
            let s = v.text()?;
            let u = if s.is_empty() {
                None
            } else {
                Some(uuid::Uuid::parse_str(s).ok()?)
            };
            let z = e.mob_mut()?.x.zombie_villager.as_deref_mut()?;
            if z.conversion < 0 {
                return None;
            }
            z.starter = u;
        }
        "anger" if matches!(name, "bee" | "zombified_piglin" | "wolf") => {
            let t = v.long()?;
            e.set_anger_end(if t > 0 { now + t } else { -1 });
        }
        "angry" if name == "zombified_piglin" => {
            // Twenty to thirty nine seconds.
            let end = if v.flag()? {
                now + i64::from(20 + e.rng.next_int(20)) * 20
            } else {
                -1
            };
            e.set_anger_end(end);
        }
        "has_stung" if name == "bee" => {
            let on = v.flag()?;
            set_bit(e, ed::bee::DATA_FLAGS_ID.index, 4, on);
            put_tag(e, "HasStung", Some(Tag::from(on)));
        }
        "rolling" if name == "bee" => set_bit(e, ed::bee::DATA_FLAGS_ID.index, 2, v.flag()?),
        "nectar" if name == "bee" => e.set_bee_nectar(v.flag()?),
        "hive" if name == "bee" => bee_mut(e)?.set_hive(pos_of(v)?),
        "flower" if name == "bee" => bee_mut(e)?.set_flower(pos_of(v)?),
        "playing_dead" if name == "axolotl" => {
            let on = v.flag()?;
            e.meta
                .set(ed::axolotl::DATA_PLAYING_DEAD.index, MetaValue::Boolean(on));
            let m = e.mob_mut()?;
            // Two hundred ticks.
            m.x.play_dead = if on { m.x.play_dead.max(200) } else { 0 };
        }
        "dancing" if name == "allay" => {
            let on = v.flag()?;
            if let Some(a) = e.mob_mut()?.x.allay.as_deref_mut() {
                a.dancing = on;
                if !on {
                    a.jukebox = None;
                }
            }
            e.meta
                .set(ed::allay::DATA_DANCING.index, MetaValue::Boolean(on));
        }
        "jukebox" if name == "allay" => {
            let p = pos_of(v)?;
            e.mob_mut()?.x.allay.as_deref_mut()?.jukebox = p;
        }
        "duplication_cooldown" if name == "allay" => {
            e.mob_mut()?.x.allay.as_deref_mut()?.duplication_cooldown = v.long()?.max(0);
        }
        "has_egg" if name == "turtle" => e.set_has_egg(v.flag()?),
        "treasure" if name == "dolphin" => {
            e.mob_mut()?.x.treasure = pos_of(v)?.map_or(Treasure::Unknown, Treasure::At);
        }
        "home" | "going_home" if name == "turtle" => {
            let Some(Behaviour::Turtle(h)) = behaviour_mut(e) else {
                return None;
            };
            if key == "home" {
                h.pos = pos_of(v)??;
            } else {
                h.going_home = v.flag()?;
            }
        }
        "attack_ticks" | "stun_ticks" | "roar_ticks" if name == "ravager" => {
            let t = v.int()?.max(0);
            let Some(Behaviour::Ravager(s)) = behaviour_mut(e) else {
                return None;
            };
            match key {
                "attack_ticks" => s.attack = t,
                "stun_ticks" => s.stunned = t,
                _ => s.roar = t,
            }
        }
        "spell" if matches!(name, "evoker" | "illusioner") => {
            let spell = v.int().filter(|s| (0..=5).contains(s))? as u8;
            if let Some(c) = e.mob_mut()?.x.caster.as_deref_mut() {
                c.spell = spell;
            }
            e.meta.set(
                ed::spellcaster_illager::DATA_SPELL_CASTING_ID.index,
                MetaValue::Byte(spell as i8),
            );
        }
        "wololo" if name == "evoker" => {
            let id = v.int()?;
            e.mob_mut()?.x.caster.as_deref_mut()?.wololo = (id >= 0).then_some(id);
        }
        "drink_ticks" if name == "witch" => {
            e.mob()?;
            e.caster().drinking = v.int()?.max(0);
        }
        "life_ticks" if name == "vex" => {
            let t = v.int()?;
            e.mob()?;
            e.caster().life = (t >= 0).then_some(t);
        }
        "summoner" if name == "vex" => {
            let id = v.int()?;
            e.mob_mut()?.x.owner = (id >= 0).then_some(id);
            e.set_kept("owner", None);
        }
        "peek" if name == "shulker" => {
            let p = v.int().filter(|p| (0..=100).contains(p))?;
            if let Some(c) = e.mob_mut()?.x.caster.as_deref_mut() {
                c.peek = Some(p);
            }
            e.meta
                .set(ed::shulker::DATA_PEEK_ID.index, MetaValue::Byte(p as i8));
        }
        "egg_lay_time" if name == "chicken" => e.set_egg_time(v.int()?),
        "invul" if name == "wither" => {
            e.set_wither_charge(v.int()?.max(0));
        }
        "state" if name == "sniffer" => {
            let st = v.int().filter(|s| (0..=6).contains(s))?;
            e.meta
                .set(ed::sniffer::DATA_STATE.index, MetaValue::SnifferState(st));
        }
        "explored" if name == "sniffer" => {
            // The last twenty spots.
            let mut list = explored_of(v.text()?)?;
            let skip = list.len().saturating_sub(20);
            list.drain(..skip);
            let Some(Behaviour::Sniffer(b)) = behaviour_mut(e) else {
                return None;
            };
            b.explored = list;
        }
        "weather" if name == "copper_golem" => {
            let w = v.int().filter(|w| (0..=3).contains(w))?;
            e.set_golem_weather(w);
        }
        "golem_state" if name == "copper_golem" => {
            let st = v.int().filter(|s| (0..=4).contains(s))?;
            e.meta.set(
                ed::copper_golem::COPPER_GOLEM_STATE.index,
                MetaValue::CopperGolemState(st),
            );
        }
        "next_weather" if name == "copper_golem" => {
            let t = v.long().filter(|t| *t >= -2)?;
            let Some(Behaviour::CopperGolem(g)) = behaviour_mut(e) else {
                return None;
            };
            g.next_weather_age = t;
        }
        "stew_effects" if name == "mooshroom" => {
            let t = stew_tag(v.text()?)?;
            put_tag(e, "stew_effects", t);
        }
        "phase" if name == "ender_dragon" => {
            use magnetite_entity::mob::Phase;
            let phase = Phase::of(v.int()?)?;
            e.dragon()?;
            e.set_phase(phase);
        }
        "podium" if name == "ender_dragon" => {
            let at = pos_of(v)??;
            e.dragon_mut()?.set_podium(Some(at));
        }
        "stand_disabled" if name == "armor_stand" => {
            let d = v.int()?;
            match e.ext_mut() {
                Some(magnetite_entity::Ext::Stand(s)) => s.disabled = d,
                _ => return None,
            }
        }
        _ => return None,
    }
    Some(())
}

// Mob gear and riding rules of happy ghasts, wolves and copper golems.

use crate::game::Game;
use crate::vehicles::golems::{Birth, come_alive};
use magnetite_block::Level;
use magnetite_block::blocks::put_container_slot;
use magnetite_block::items::stack::item_in_tag;
use magnetite_block::pattern::Build;
use magnetite_entity::Gone;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::enchant_fx::has_component;
use magnetite_entity::entity_events::{Who, change_block};
use magnetite_entity::{Effect, Vec3, item_from_nbt};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;

// Shared read of an entity.
fn peek(game: &Game, id: i32) -> Option<&crate::game::GameEntity> {
    // Safe because nothing ticks entities in the commit phase.
    unsafe { game.entities.get_shared(id) }
}

// A player not riding a happy ghast stands on top of one.
fn player_above(game: &Game, ghast: i32) -> bool {
    let Some(g) = peek(game, ghast) else {
        return false;
    };
    let b = g.bbox();
    let (lo, hi) = (
        Vec3::new(
            b.min.x - 1.0,
            b.max.y - 9.999_999_747_378_752e-6,
            b.min.z - 1.0,
        ),
        Vec3::new(
            b.max.x + 1.0,
            b.max.y + (b.max.y - b.min.y) / 2.0,
            b.max.z + 1.0,
        ),
    );
    game.world_views().any(|(&id, _)| {
        let Some(p) = peek(game, id) else {
            return false;
        };
        if p.dim != g.dim
            || p.player()
                .is_some_and(|s| s.game_mode == magnetite_command::GameMode::Spectator)
        {
            return false;
        }
        // The root vehicle stands in for a riding player.
        let mut root = p;
        while let Some(v) = root.vehicle.and_then(|v| peek(game, v)) {
            root = v;
        }
        if root.is_happy_ghast() {
            return false;
        }
        let at = root.pos;
        at.x >= lo.x && at.x < hi.x && at.y >= lo.y && at.y < hi.y && at.z >= lo.z && at.z < hi.z
    })
}

/// A rider boarded a vehicle.
pub(crate) fn ghast_boarded(game: &mut Game, vehicle: i32, first: bool) {
    if !peek(game, vehicle).is_some_and(|v| v.is_happy_ghast()) {
        return;
    }
    let above = player_above(game, vehicle);
    let mut fx = Vec::new();
    if let Some(v) = game.entities.get_mut(vehicle) {
        v.happy_ghast_boarded(first, above, &mut fx);
    }
    game.apply_effects(fx);
}

/// A rider left a vehicle.
pub(crate) fn ghast_unboarded(game: &mut Game, vehicle: i32) {
    let mut fx = Vec::new();
    match game.entities.get_mut(vehicle) {
        Some(v) if v.is_happy_ghast() => v.happy_ghast_unboarded(&mut fx),
        _ => return,
    }
    game.apply_effects(fx);
}

/// Bred sniffers drop an egg with a plop.
pub(crate) fn lay_sniffer_egg(game: &mut Game, pos: Vec3) {
    let Some(egg) = magnetite_data::registries::ITEM.id("sniffer_egg") else {
        return;
    };
    let stack = magnetite_protocol::types::ItemStack::new(egg as i32, 1);
    let id = game.entities.reserve_id();
    let e = magnetite_entity::new_item(id, pos, stack, None, 10, magnetite_entity::entity_rng());
    let mut rng = magnetite_entity::Rng::new(game.tick ^ 0x5eed);
    let pitch = (rng.next_float() - rng.next_float()) * 0.2 + 0.5;
    if let Some(packet) = magnetite_entity::sound_packet(
        "minecraft:entity.sniffer.egg_plop",
        magnetite_entity::NEUTRAL,
        pos,
        1.0,
        pitch,
        rng.next_long(),
    ) {
        game.apply_effects(vec![magnetite_entity::Effect::Sound { pos, packet }]);
    }
    game.add_entity(magnetite_entity::spawned(e));
}

// Chests copper golems work with.

const CHEST_SLOTS: usize = 27;

fn chest_kind(state: u32) -> bool {
    magnetite_entity::mob::copper_golem::is_source(state)
        || magnetite_entity::mob::copper_golem::is_destination(state)
}

fn lease_chunk<'a>(
    lease: &'a magnetite_lattice::TileLease<'_>,
    p: [i32; 3],
) -> Option<&'a magnetite_world::Chunk> {
    let at = magnetite_world::ChunkPos::new(p[0] >> 4, p[2] >> 4);
    lease.chunk(at).ok().flatten()
}

fn lease_block(lease: &magnetite_lattice::TileLease<'_>, p: [i32; 3]) -> u32 {
    lease_chunk(lease, p).map_or(0, |c| {
        c.block((p[0] & 15) as usize, p[1], (p[2] & 15) as usize)
    })
}

fn lease_data<'a>(
    lease: &'a magnetite_lattice::TileLease<'_>,
    p: [i32; 3],
) -> Option<&'a Compound> {
    let c = lease_chunk(lease, p)?;
    c.block_entity(p[0] & 15, p[1], p[2] & 15)
        .map(|be| &be.data)
}

/// The chest at a block as a mob in a lease sees it.
pub(crate) fn container_at(
    lease: &magnetite_lattice::TileLease<'_>,
    dim: u8,
    pos: [i32; 3],
) -> Option<magnetite_entity::ContainerFacts> {
    let state = lease_block(lease, pos);
    if !chest_kind(state) {
        return None;
    }
    let halves = crate::containers::chest_halves(state, pos);
    let name = crate::dimension::name(dim);
    let viewers = |p: &[i32; 3]| crate::containers::viewer_count(name, *p);
    let locked = |p: &[i32; 3]| lease_data(lease, *p).is_some_and(|d| d.contains_key("lock"));
    let above = lease_block(lease, [pos[0], pos[1] + 1, pos[2]]);
    Some(magnetite_entity::ContainerFacts {
        pos,
        state,
        viewers: halves.iter().map(viewers).max().unwrap_or(0),
        locked: halves.iter().any(locked),
        other: halves.iter().copied().find(|p| *p != pos),
        blocked: magnetite_data::blocks::is_solid_render(above),
    })
}

// The item id of a saved stack.
fn saved_item(saved: &Compound) -> Option<i32> {
    let id = magnetite_data::registries::ITEM.id(saved.get("id")?.as_str()?)?;
    let count = saved.get("count").and_then(Tag::as_i64).unwrap_or(1);
    (id != 0 && count > 0).then_some(id as i32)
}

/// True when a chest in a lease holds an item of a kind or anything at all.
pub(crate) fn container_holds(
    lease: &magnetite_lattice::TileLease<'_>,
    pos: [i32; 3],
    item: Option<i32>,
) -> bool {
    let halves = crate::containers::chest_halves(lease_block(lease, pos), pos);
    halves.into_iter().any(|p| {
        let saved = lease_data(lease, p).map(saved_slots);
        saved.into_iter().flatten().flatten().any(|c| {
            let id = saved_item(c);
            id.is_some() && (item.is_none() || item == id)
        })
    })
}

// What the slots of one chest hold.
fn saved_slots(data: &Compound) -> [Option<&Compound>; CHEST_SLOTS] {
    let mut out = [None; CHEST_SLOTS];
    let Some(Tag::List(list)) = data.get("Items") else {
        return out;
    };
    for c in list.iter().filter_map(Tag::as_compound) {
        let slot = c.get("Slot").and_then(Tag::as_i64);
        let slot = slot.and_then(|s| usize::try_from(s).ok());
        if let Some(place) = slot.and_then(|s| out.get_mut(s)) {
            *place = Some(c);
        }
    }
    out
}

/// Chests in loaded lease chunks around a block.
pub(crate) fn containers_near(
    lease: &magnetite_lattice::TileLease<'_>,
    dim: u8,
    center: [i32; 3],
    h: i32,
    v: i32,
    out: &mut Vec<magnetite_entity::ContainerFacts>,
) {
    let r = h.div_euclid(16) + 1;
    let (cx, cz) = (center[0] >> 4, center[2] >> 4);
    for x in cx - r..=cx + r {
        for z in cz - r..=cz + r {
            let Ok(Some(c)) = lease.chunk(magnetite_world::ChunkPos::new(x, z)) else {
                continue;
            };
            for &key in c.block_entities.keys() {
                let p = c.key_pos(key);
                if (p[1] - center[1]).abs() > v
                    || (p[0] - center[0]).abs() > h
                    || (p[2] - center[2]).abs() > h
                {
                    continue;
                }
                if let Some(f) = container_at(lease, dim, p) {
                    out.push(f);
                }
            }
        }
    }
}

/// Carries out chest work, statues and the skeleton trap for mobs.
pub(crate) fn mob_work(game: &mut Game, w: magnetite_entity::mob::copper_golem::MobWork) {
    use magnetite_entity::mob::copper_golem::MobWork;
    match w {
        MobWork::ChestLid { golem, pos, open } => {
            game.with_level(|l| crate::containers::mob_lid(l, pos, open, golem));
        }
        MobWork::ChestTake { golem, pos } => chest_transfer(game, golem, pos, true),
        MobWork::ChestPut { golem, pos } => chest_transfer(game, golem, pos, false),
        MobWork::Statue {
            golem,
            pose,
            facing,
        } => turn_to_statue(game, golem, pose, facing),
        MobWork::SkeletonTrap { horse } => crate::mob_world::spring_trap(game, horse),
        MobWork::GiftFlower { golem, target } => gift_flower(game, golem, target),
        MobWork::LeashHeld { holder } => {
            if let Some(g) = game.entities.get_mut(holder).filter(|g| g.is_happy_ghast()) {
                g.happy_ghast_hold_leash();
            }
        }
    }
}

// A copper golem near an iron golem gets the offered poppy.
fn gift_flower(game: &mut Game, golem: i32, target: i32) {
    use magnetite_entity::mob::equip::SADDLE;
    let Some(area) = peek(game, golem)
        .filter(|g| g.is_alive())
        .map(|g| g.bbox().inflate(6.0, 2.0, 6.0))
    else {
        return;
    };
    let Some(poppy) = magnetite_data::registries::ITEM.id("poppy") else {
        return;
    };
    let Some(e) = game.entities.get_mut(target) else {
        return;
    };
    let accepts = magnetite_block::items::stack::in_tag(
        "minecraft:entity_type",
        "minecraft:accepts_iron_golem_gift",
        e.kind.id as i32,
    );
    if !accepts || !e.is_alive() || !e.equipment(SADDLE).is_empty() || !area.intersects(&e.bbox()) {
        return;
    }
    e.hold(
        SADDLE,
        magnetite_protocol::types::ItemStack::new(poppy as i32, 1),
    );
}

// Takes items of the first stack of a chest.
fn chest_take(l: &mut dyn Level, halves: &[[i32; 3]]) -> ItemStack {
    for &p in halves {
        let Some(be) = l.block_entity(p) else {
            continue;
        };
        let slots = saved_slots(&be.data).into_iter().enumerate();
        let first = slots
            .filter_map(|(slot, c)| Some((slot, item_from_nbt(c?)?)))
            .next();
        let Some((slot, stack)) = first else {
            continue;
        };
        let mut left = [stack];
        let taken = magnetite_entity::mob::copper_golem::take_from(&mut left);
        if let Some(be) = l.block_entity_mut(p) {
            put_container_slot(be, slot, &left[0]);
        }
        return taken;
    }
    ItemStack::empty()
}

// Puts a stack into a chest and gives what is left of it.
fn chest_put(l: &mut dyn Level, halves: &[[i32; 3]], mut held: ItemStack) -> ItemStack {
    for &p in halves {
        let Some(be) = l.block_entity_mut(p) else {
            continue;
        };
        for slot in 0..CHEST_SLOTS {
            if held.is_empty() {
                return held;
            }
            let there = match saved_slots(&be.data)[slot] {
                None => Some(ItemStack::empty()),
                Some(c) if saved_item(c) == Some(held.item) => item_from_nbt(c),
                Some(_) => None,
            };
            let Some(there) = there else {
                continue;
            };
            let before = there.count;
            let mut place = [there];
            held = magnetite_entity::mob::copper_golem::put_into(&mut place, held);
            if place[0].count != before {
                put_container_slot(be, slot, &place[0]);
            }
        }
    }
    held
}

// Moves items between a chest and the hand of a golem.
fn chest_transfer(game: &mut Game, golem: i32, pos: [i32; 3], take: bool) {
    use magnetite_entity::mob::equip::MAINHAND;
    let Some(held) = game
        .entities
        .get(golem)
        .filter(|e| e.is_alive())
        .map(|e| e.equipment(MAINHAND))
    else {
        return;
    };
    let hand = game.with_level(|l| {
        let state = l.block(pos);
        if !chest_kind(state) {
            return None;
        }
        let halves = crate::containers::chest_halves(state, pos);
        let hand = if take {
            chest_take(l, &halves)
        } else {
            chest_put(l, &halves, held)
        };
        for &p in &halves {
            magnetite_block::update_neighbour_for_output_signal(
                l,
                p,
                magnetite_block::state::block_id(state),
            );
        }
        Some(hand)
    });
    let Some(hand) = hand else {
        return;
    };
    if let Some(e) = game.entities.get_mut(golem) {
        if !take && hand.is_empty() {
            e.clear_memories();
        }
        e.hold(MAINHAND, hand);
    }
}

pub(crate) fn sound_at(
    game: &mut Game,
    name: &str,
    category: i32,
    pos: Vec3,
    volume: f32,
    pitch: f32,
) {
    let mut rng = magnetite_entity::Rng::new(game.tick ^ pos.x.to_bits() ^ pos.z.to_bits());
    if let Some(packet) =
        magnetite_entity::sound_packet(name, category, pos, volume, pitch, rng.next_long())
    {
        game.apply_effects(vec![magnetite_entity::Effect::Sound { pos, packet }]);
    }
}

// A fully oxidized golem becomes a statue block.
fn turn_to_statue(game: &mut Game, golem: i32, pose: u8, facing: u8) {
    let Some(e) = game.entities.get(golem).filter(|e| e.is_alive()) else {
        return;
    };
    let pos = [
        e.pos.x.floor() as i32,
        e.pos.y.floor() as i32,
        e.pos.z.floor() as i32,
    ];
    let name = match e
        .meta
        .get(magnetite_data::entity_data::entity::DATA_CUSTOM_NAME.index)
    {
        Some(magnetite_protocol::types::MetaValue::OptionalComponent(Some(c))) => Some(c.to_nbt()),
        _ => None,
    };
    let at = e.pos;
    let who = Who::of(e);
    let Some(base) = magnetite_data::blocks::default_state("oxidized_copper_golem_statue") else {
        return;
    };
    if !magnetite_data::blocks::is_air_state(game.bs(pos)) {
        return;
    }
    let facing_name = ["south", "west", "north", "east"][usize::from(facing & 3)];
    let pose_name = magnetite_block::blocks::POSES[usize::from(pose) % 4];
    let state = magnetite_block::state::with(
        magnetite_block::state::with(base, "copper_golem_pose", pose_name),
        "facing",
        facing_name,
    );
    if change_block(who, pos, state) {
        return;
    }
    game.with_level(|l| {
        magnetite_block::set_block(l, pos, state, magnetite_block::flags::ALL);
        if let (Some(name), Some(be)) = (name, l.block_entity_mut(pos)) {
            let mut comps = magnetite_nbt::Compound::new();
            comps.insert("minecraft:custom_name".into(), name);
            be.data
                .insert("components".into(), magnetite_nbt::Tag::Compound(comps));
        }
    });
    game.drop_preserved(golem);
    let mut fx = Vec::new();
    if let Some(e) = game.entities.get_mut(golem) {
        e.unleash(magnetite_entity::drop_rules::entity_drops(), &mut fx);
    }
    game.apply_effects(fx);
    sound_at(
        game,
        "minecraft:entity.copper_golem_become_statue",
        magnetite_entity::NEUTRAL,
        at,
        1.0,
        1.0,
    );
    game.remove_entity(golem, Gone::Quiet);
}

// Oxidation stage and wax of a copper block.
fn copper_stage(name: &str) -> Option<(u8, bool)> {
    let waxed = name.starts_with("minecraft:waxed_");
    let base = name
        .trim_start_matches("minecraft:")
        .trim_start_matches("waxed_");
    let stage = match base {
        "copper_block" => 0,
        "exposed_copper" => 1,
        "weathered_copper" => 2,
        "oxidized_copper" => 3,
        _ => return None,
    };
    Some((stage, waxed))
}

/// A carved pumpkin on a copper block builds a copper golem on a new copper chest.
pub(crate) fn try_copper_golem(game: &mut Game, pos: [i32; 3]) -> bool {
    let Some(found) = Build::Copper.find(&|p| game.bs(p), pos) else {
        return false;
    };
    let (head, below) = (found.at(0, 0), found.at(0, 1));
    let (top, base) = (game.bs(head), game.bs(below));
    let (stage, waxed) = copper_stage(magnetite_block::state::name(base)).unwrap_or((0, false));
    let facing = magnetite_block::state::prop(top, "facing").unwrap_or("north");
    let birth = Birth {
        build: Build::Copper,
        kind: "minecraft:copper_golem",
        reason: SpawnReason::BuildCopperGolem,
        foot: head,
        lift: 0.05,
        range: 5.0,
    };
    let golem = come_alive(game, &birth, &found, |e| {
        e.set_golem_weather(i32::from(stage));
    });
    if golem.is_none() {
        return false;
    }
    let stages = ["", "exposed_", "weathered_", "oxidized_"];
    let chest = format!(
        "{}{}copper_chest",
        if waxed { "waxed_" } else { "" },
        stages[usize::from(stage)]
    );
    game.with_level(|l| {
        if let Some(s) = magnetite_data::blocks::default_state(&chest) {
            // The chest joins a free copper chest beside it.
            let dir =
                magnetite_block::Dir::from_name(facing).unwrap_or(magnetite_block::Dir::North);
            let s = magnetite_block::blocks::chest_state_at(l, below, s, dir);
            magnetite_block::set_block(l, below, s, magnetite_block::flags::CLIENTS);
        }
    });
    if let Some(p) = golem.and_then(|id| game.entities.get(id)).map(|e| e.pos) {
        sound_at(
            game,
            "minecraft:entity.copper_golem.spawn",
            magnetite_entity::NEUTRAL,
            p,
            1.0,
            1.0,
        );
    }
    true
}

/// What a gear click does to the item a player holds.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Held {
    /// The stack stays as it is.
    Keep,
    /// One item is used up unless the player is creative.
    Consume,
    /// The stack becomes this one.
    Replace(magnetite_protocol::types::ItemStack),
    /// The tool wears by one point.
    Wear,
}

fn item_named(stack: &magnetite_protocol::types::ItemStack, name: &str) -> bool {
    !stack.is_empty() && magnetite_data::registries::ITEM.name(stack.item as u32) == Some(name)
}

fn gear_sound(e: &mut crate::game::GameEntity, name: &str, category: i32, fx: &mut Vec<Effect>) {
    let seed = e.rng.next_long();
    if let Some(packet) = magnetite_entity::sound_packet(name, category, e.pos, 1.0, 1.0, seed) {
        fx.push(Effect::Sound { pos: e.pos, packet });
    }
}

fn block_pos(e: &crate::game::GameEntity) -> [i32; 3] {
    [
        e.pos.x.floor() as i32,
        e.pos.y.floor() as i32,
        e.pos.z.floor() as i32,
    ]
}

// Vanilla EquipmentSlot VALUES order by the slot numbers of the mob equipment.
const SHEAR_ORDER: [usize; 8] = [0, 1, 2, 3, 4, 5, 6, 7];

// Shears take off a piece of gear that allows it.
fn shear_gear(
    p: &crate::game::GameEntity,
    e: &mut crate::game::GameEntity,
    creative: bool,
    fx: &mut Vec<Effect>,
) -> Option<Held> {
    let name = e.mob()?.x.name;
    // A wolf lets only its owner take its armor.
    let allowed = if name == "wolf" {
        e.owner_uuid() == Some(p.uuid)
    } else {
        e.passengers.is_empty()
    };
    if !allowed {
        return None;
    }
    for slot in SHEAR_ORDER {
        let stack = e.equipment(slot);
        if stack.is_empty() {
            continue;
        }
        let Some(wear) = magnetite_entity::item_info::equippable(&stack) else {
            continue;
        };
        if !wear.can_be_sheared {
            continue;
        }
        let locked = has_component(&stack, "prevent_armor_change");
        if locked && !creative {
            continue;
        }
        let sound = wear.shearing_sound.clone();
        e.set_equipment(slot, magnetite_protocol::types::ItemStack::empty());
        crate::gameevents::emit(
            fx,
            magnetite_entity::gameevent::GameEvent::Shear,
            e.pos.to_array(),
            Some(p.id),
        );
        let n = e.max_passengers().max(1);
        let sum = (0..n).fold(Vec3::ZERO, |acc, i| acc + e.seat(i));
        let at = e.pos + sum * (1.0 / n as f64);
        let it = magnetite_entity::new_item(
            0,
            at,
            stack.clone(),
            None,
            10,
            magnetite_entity::entity_rng(),
        );
        e.drop_by(it, fx);
        fx.push(Effect::Trigger {
            player: p.id,
            trigger: "minecraft:player_sheared_equipment",
            args: vec![
                ("item", magnetite_entity::TArg::Item(stack)),
                ("entity", magnetite_entity::TArg::Ent(e.id)),
            ],
        });
        if let Some(sound) = sound {
            let seed = e.rng.next_long();
            let source = magnetite_entity::NEUTRAL;
            let packet = magnetite_entity::packet_of(sound, source, e.pos, 1.0, 1.0, seed);
            fx.push(Effect::Sound { pos: e.pos, packet });
        }
        return Some(Held::Wear);
    }
    None
}

// Wax, scrape and the carried item of a copper golem.
fn golem_click(
    (p, hand): (&crate::game::GameEntity, u8),
    e: &mut crate::game::GameEntity,
    held: &magnetite_protocol::types::ItemStack,
    fx: &mut Vec<Effect>,
) -> Option<Held> {
    use magnetite_entity::GameOp;
    use magnetite_entity::mob::equip::MAINHAND;
    if held.is_empty() {
        let carried = e.equipment(MAINHAND);
        if carried.is_empty() {
            return None;
        }
        // The golem tosses what it carries to the player.
        let from = Vec3::new(e.pos.x, e.pos.y + e.eye_height() - 0.3, e.pos.z);
        let mut it =
            magnetite_entity::new_item(0, from, carried, None, 10, magnetite_entity::entity_rng());
        let d = p.pos - e.pos;
        let len = d.length();
        if len > 1.0e-4 {
            it.vel = d * (0.3 / len);
        }
        e.drop_by(it, fx);
        e.set_equipment(MAINHAND, magnetite_protocol::types::ItemStack::empty());
        return Some(Held::Keep);
    }
    let pos = block_pos(e);
    let antenna = e.equipment(magnetite_entity::mob::equip::SADDLE);
    if item_named(held, "minecraft:shears")
        && !antenna.is_empty()
        && item_in_tag("minecraft:shearable_from_copper_golem", antenna.item)
    {
        let Some(drops) = crate::life_events::shear((p.id, hand), e, held, vec![antenna]) else {
            crate::player_events::resync_hands(p);
            return Some(Held::Keep);
        };
        gear_sound(e, "minecraft:entity.copper_golem.shear", 7, fx);
        e.set_equipment(
            magnetite_entity::mob::equip::SADDLE,
            magnetite_protocol::types::ItemStack::empty(),
        );
        let at = e.pos + Vec3::new(0.0, 1.5, 0.0);
        for drop in drops {
            let rng = magnetite_entity::entity_rng();
            let it = magnetite_entity::new_item(0, at, drop, None, 10, rng);
            e.drop_by(it, fx);
        }
        crate::gameevents::emit(
            fx,
            magnetite_entity::gameevent::GameEvent::Shear,
            e.pos.to_array(),
            Some(p.id),
        );
        return Some(Held::Wear);
    }
    let axe = item_in_tag("minecraft:axes", held.item);
    if item_named(held, "minecraft:honeycomb") && !e.golem_waxed() {
        e.set_golem_waxed(true);
        fx.push(Effect::Game(GameOp::LevelEvent {
            event: 3003,
            pos,
            data: 0,
        }));
        // The wax sound comes from the middle of the block.
        let at = Vec3::new(
            f64::from(pos[0]) + 0.5,
            f64::from(pos[1]) + 0.5,
            f64::from(pos[2]) + 0.5,
        );
        let seed = e.rng.next_long();
        if let Some(packet) =
            magnetite_entity::sound_packet("minecraft:item.honeycomb.wax_on", 4, at, 1.0, 1.0, seed)
        {
            fx.push(Effect::Sound { pos: at, packet });
        }
        return Some(Held::Consume);
    }
    if axe && e.golem_waxed() {
        e.set_golem_waxed(false);
        gear_sound(
            e,
            "minecraft:item.axe.scrape",
            magnetite_entity::NEUTRAL,
            fx,
        );
        fx.push(Effect::Game(GameOp::LevelEvent {
            event: 3004,
            pos,
            data: 0,
        }));
        return Some(Held::Wear);
    }
    if axe && e.scrape_golem() {
        gear_sound(
            e,
            "minecraft:item.axe.scrape",
            magnetite_entity::NEUTRAL,
            fx,
        );
        fx.push(Effect::Game(GameOp::LevelEvent {
            event: 3005,
            pos,
            data: 0,
        }));
        return Some(Held::Wear);
    }
    None
}

// Wolf armor goes on by hand and scutes mend it.
fn wolf_click(
    p: &crate::game::GameEntity,
    e: &mut crate::game::GameEntity,
    held: &magnetite_protocol::types::ItemStack,
    fx: &mut Vec<Effect>,
) -> Option<Held> {
    use magnetite_entity::mob::equip::BODY;
    let (health, max, baby) = e.mob().map(|m| (m.health, m.max_health, m.x.age < 0))?;
    if e.owner_uuid() != Some(p.uuid) || held.is_empty() {
        return None;
    }
    let item = magnetite_data::registries::ITEM
        .name(held.item as u32)
        .unwrap_or("")
        .trim_start_matches("minecraft:");
    // Food heals first and collar dyes are their own use.
    let dyes = item_in_tag("minecraft:wolf_collar_dyes", held.item);
    if magnetite_entity::mob::feed::is_food("wolf", item) && health < max || dyes {
        return None;
    }
    let fits = magnetite_entity::item_info::equip_slot(held) == Some("body")
        && magnetite_entity::item_info::may_wear(held, e.kind.id);
    if fits && e.equipment(BODY).is_empty() && !baby {
        let mut one = held.clone();
        one.count = 1;
        e.hold(BODY, one);
        let seed = e.rng.next_long();
        fx.extend(e.equip_sound(BODY, held, seed));
        return Some(Held::Consume);
    }
    if e.repair_wolf_armor(held, fx) {
        // Mending always takes the scute.
        let mut left = held.clone();
        left.count -= 1;
        return Some(Held::Replace(left));
    }
    None
}

/// A player uses an item on a mob. None when the click is not gear.
pub(crate) fn click(
    (p, hand): (&crate::game::GameEntity, u8),
    e: &mut crate::game::GameEntity,
    held: &magnetite_protocol::types::ItemStack,
    sneaking: bool,
    creative: bool,
    fx: &mut Vec<Effect>,
) -> Option<Held> {
    if item_named(held, "minecraft:shears")
        && !sneaking
        && let Some(h) = shear_gear(p, e, creative, fx)
    {
        return Some(h);
    }
    match e.mob()?.x.name {
        "copper_golem" => golem_click((p, hand), e, held, fx),
        "wolf" => wolf_click(p, e, held, fx),
        _ => None,
    }
}

#[cfg(test)]
#[path = "mob_gear_tests.rs"]
mod tests;

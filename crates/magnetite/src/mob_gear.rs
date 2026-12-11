// Mob gear and riding rules of happy ghasts, wolves and copper golems, like vanilla.

use crate::game::Game;
use magnetite_block::Level as _;
use magnetite_entity::{Effect, Vec3};

// Shared read of an entity, safe because the commit phase is single threaded.
fn peek(game: &Game, id: i32) -> Option<&crate::game::GameEntity> {
    // Safe because nothing ticks entities in the commit phase.
    unsafe { game.entities.get_shared(id) }
}

// A player not riding a happy ghast stands on top of one, like vanilla scanPlayerAboveGhast.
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

/// A rider boarded a vehicle, a happy ghast lowers its goggles and may stop holding still.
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

/// A rider left a vehicle, a happy ghast holds still and raises its goggles when empty.
pub(crate) fn ghast_unboarded(game: &mut Game, vehicle: i32) {
    let mut fx = Vec::new();
    match game.entities.get_mut(vehicle) {
        Some(v) if v.is_happy_ghast() => v.happy_ghast_unboarded(&mut fx),
        _ => return,
    }
    game.apply_effects(fx);
}

/// Bred sniffers drop an egg with a plop, like vanilla Sniffer spawnChildFromBreeding.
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

fn chest_kind(state: u32) -> bool {
    magnetite_entity::mob::copper_golem::is_source(state)
        || magnetite_entity::mob::copper_golem::is_destination(state)
}

// Reads a chest and its other half through block and data readers, like ChestBlock getContainer.
fn facts_with(
    dim: u8,
    pos: [i32; 3],
    block: &dyn Fn([i32; 3]) -> u32,
    data: &dyn Fn([i32; 3]) -> Option<magnetite_nbt::Compound>,
) -> Option<magnetite_entity::ContainerFacts> {
    let state = block(pos);
    if !chest_kind(state) {
        return None;
    }
    let halves = crate::containers::chest_halves(state, pos);
    let name = crate::dimension::name(dim);
    let mut items = Vec::new();
    let mut viewers = 0;
    let mut locked = false;
    for &p in &halves {
        let d = data(p).unwrap_or_default();
        items.extend(magnetite_inventory::furnace::read_items(&d, 27));
        locked |= d.contains_key("lock");
        viewers = viewers.max(crate::containers::viewer_count(name, p));
    }
    let above = block([pos[0], pos[1] + 1, pos[2]]);
    Some(magnetite_entity::ContainerFacts {
        pos,
        state,
        items,
        viewers,
        locked,
        other: halves.iter().copied().find(|p| *p != pos),
        blocked: magnetite_data::blocks::is_solid_render(above),
    })
}

fn lease_block(lease: &magnetite_lattice::TileLease<'_>, p: [i32; 3]) -> u32 {
    lease
        .chunk(magnetite_world::ChunkPos::new(p[0] >> 4, p[2] >> 4))
        .ok()
        .flatten()
        .map_or(0, |c| {
            c.block((p[0] & 15) as usize, p[1], (p[2] & 15) as usize)
        })
}

fn lease_data(
    lease: &magnetite_lattice::TileLease<'_>,
    p: [i32; 3],
) -> Option<magnetite_nbt::Compound> {
    let c = lease
        .chunk(magnetite_world::ChunkPos::new(p[0] >> 4, p[2] >> 4))
        .ok()
        .flatten()?;
    c.block_entities
        .get(&magnetite_world::local_key(p[0], p[1], p[2]))
        .map(|be| be.data.clone())
}

/// The chest at a block as a copper golem in a lease sees it.
pub(crate) fn container_at(
    lease: &magnetite_lattice::TileLease<'_>,
    dim: u8,
    pos: [i32; 3],
) -> Option<magnetite_entity::ContainerFacts> {
    facts_with(dim, pos, &|p| lease_block(lease, p), &|p| {
        lease_data(lease, p)
    })
}

/// Chests in loaded lease chunks around a block, like the chunk walk of getTransportTarget.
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

// A copper golem near an iron golem gets the offered poppy, like OfferFlowerGoal stop.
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
    // The antenna slot always drops on death, like setGuaranteedDrop.
    e.set_equipment(
        SADDLE,
        magnetite_protocol::types::ItemStack::new(poppy as i32, 1),
    );
}

// Moves items between a chest and the hand of a golem, like pickUpItems and putDownItem.
fn chest_transfer(game: &mut Game, golem: i32, pos: [i32; 3], take: bool) {
    use magnetite_entity::mob::copper_golem::{put_into, take_from};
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
        let mut items = Vec::new();
        for &p in &halves {
            let d = l
                .block_entity(p)
                .map(|be| be.data.clone())
                .unwrap_or_default();
            items.extend(magnetite_inventory::furnace::read_items(&d, 27));
        }
        let hand = if take {
            take_from(&mut items)
        } else {
            put_into(&mut items, held.clone())
        };
        for (i, &p) in halves.iter().enumerate() {
            if let Some(be) = l.block_entity_mut(p) {
                magnetite_inventory::furnace::write_items(
                    &mut be.data,
                    &items[i * 27..(i + 1) * 27],
                );
            }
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
        e.set_equipment(MAINHAND, hand);
        // Carried items always drop, like setGuaranteedDrop.
        if let Some(m) = e.mob_mut() {
            m.x.equip.drop[MAINHAND] = 2.0;
        }
    }
}

fn sound_at(game: &mut Game, name: &str, category: i32, pos: Vec3, volume: f32, pitch: f32) {
    let mut rng = magnetite_entity::Rng::new(game.tick ^ pos.x.to_bits() ^ pos.z.to_bits());
    if let Some(packet) =
        magnetite_entity::sound_packet(name, category, pos, volume, pitch, rng.next_long())
    {
        game.apply_effects(vec![magnetite_entity::Effect::Sound { pos, packet }]);
    }
}

// A fully oxidized golem becomes a statue block, like CopperGolem turnToStatue.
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
    let held = e.equipment(magnetite_entity::mob::equip::MAINHAND);
    let at = e.pos;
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
    game.with_level(|l| {
        magnetite_block::set_block(l, pos, state, magnetite_block::flags::ALL);
        if let (Some(name), Some(be)) = (name, l.block_entity_mut(pos)) {
            let mut comps = magnetite_nbt::Compound::new();
            comps.insert("minecraft:custom_name".into(), name);
            be.data
                .insert("components".into(), magnetite_nbt::Tag::Compound(comps));
        }
    });
    if !held.is_empty() {
        let it = magnetite_entity::new_item(0, at, held, None, 10, magnetite_entity::entity_rng());
        game.apply_effects(vec![magnetite_entity::Effect::Spawn(Box::new(it))]);
    }
    sound_at(
        game,
        "minecraft:entity.copper_golem_become_statue",
        magnetite_entity::NEUTRAL,
        at,
        1.0,
        1.0,
    );
    game.remove_entity(golem);
}

// Oxidation stage and wax of a copper block, the copper chest it becomes follows them.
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
    let below = [pos[0], pos[1] - 1, pos[2]];
    let (top, base) = (game.bs(pos), game.bs(below));
    let Some((stage, waxed)) = copper_stage(magnetite_block::state::name(base)) else {
        return false;
    };
    if !magnetite_block::items::stack::block_in_tag(
        "minecraft:copper",
        magnetite_block::state::block_id(base),
    ) {
        return false;
    }
    let facing = magnetite_block::state::prop(top, "facing").unwrap_or("north");
    // The pattern blocks go without neighbour updates and with break particles.
    game.with_level(|l| {
        for (p, s) in [(pos, top), (below, base)] {
            magnetite_block::set_block(l, p, 0, magnetite_block::flags::CLIENTS);
            l.level_event(2001, p, s as i32);
        }
    });
    let at = [
        f64::from(pos[0]) + 0.5,
        f64::from(pos[1]) + 0.05,
        f64::from(pos[2]) + 0.5,
    ];
    let golem = game.summon("minecraft:copper_golem", at);
    if let Some(id) = golem {
        if let Some(e) = game.entities.get_mut(id) {
            e.yaw = 0.0;
            e.head_yaw = 0.0;
            e.body_yaw = 0.0;
            e.set_golem_weather(i32::from(stage));
        }
        game.summoned_near(id, 5.0);
    }
    let stages = ["", "exposed_", "weathered_", "oxidized_"];
    let chest = format!(
        "{}{}copper_chest",
        if waxed { "waxed_" } else { "" },
        stages[usize::from(stage)]
    );
    game.with_level(|l| {
        for p in [pos, below] {
            magnetite_block::update_neighbors_at(l, p, 0);
        }
        if let Some(s) = magnetite_data::blocks::default_state(&chest) {
            // The chest joins a free copper chest beside it, like getFromCopperBlock.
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
    /// The stack becomes this one, like a worn tool.
    Replace(magnetite_protocol::types::ItemStack),
}

fn item_named(stack: &magnetite_protocol::types::ItemStack, name: &str) -> bool {
    !stack.is_empty() && magnetite_data::registries::ITEM.name(stack.item as u32) == Some(name)
}

// One point of wear on the used tool, none in creative, like hurtAndBreak.
fn worn(
    e: &mut crate::game::GameEntity,
    held: &magnetite_protocol::types::ItemStack,
    creative: bool,
) -> Held {
    if creative {
        return Held::Keep;
    }
    let mut s = held.clone();
    let (pid, rng) = (e.id, &mut e.rng);
    magnetite_entity::player_hooks::hurt(pid, &mut s, 1, &mut |b| rng.next_int(b));
    Held::Replace(s)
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

// Shears take off a piece of gear that allows it, like Mob attemptToShearEquipment.
fn shear_gear(
    p: &crate::game::GameEntity,
    e: &mut crate::game::GameEntity,
    held: &magnetite_protocol::types::ItemStack,
    creative: bool,
    fx: &mut Vec<Effect>,
) -> Option<Held> {
    let name = e.mob()?.x.name;
    // A wolf lets only its owner take its armor, others mobs keep gear while ridden.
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
        let Some(eq) = magnetite_entity::item_info::default_component(&stack, "equippable") else {
            continue;
        };
        if eq
            .get("can_be_sheared")
            .and_then(serde_json::Value::as_bool)
            != Some(true)
        {
            continue;
        }
        let locked = magnetite_entity::item_info::enchantments(&stack)
            .iter()
            .any(|(n, _)| n == "binding_curse");
        if locked && !creative {
            continue;
        }
        let sound = eq
            .get("shearing_sound")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("minecraft:item.shears.snip")
            .to_owned();
        e.set_equipment(slot, magnetite_protocol::types::ItemStack::empty());
        crate::gameevents::emit(
            fx,
            magnetite_entity::gameevent::GameEvent::Shear,
            e.pos.to_array(),
            Some(p.id),
        );
        let n = e.max_passengers().max(1);
        let sum = (0..n).fold(Vec3::ZERO, |acc, i| {
            acc + e.passenger_attachment(magnetite_entity::player_type(), i)
        });
        let at = e.pos + sum * (1.0 / n as f64);
        let it = magnetite_entity::new_item(
            0,
            at,
            stack.clone(),
            None,
            10,
            magnetite_entity::entity_rng(),
        );
        fx.push(Effect::Spawn(Box::new(it)));
        fx.push(Effect::Trigger {
            player: p.id,
            trigger: "minecraft:player_sheared_equipment",
            args: vec![
                ("item", magnetite_entity::TArg::Item(stack)),
                ("entity", magnetite_entity::TArg::Ent(e.id)),
            ],
        });
        gear_sound(e, &sound, magnetite_entity::NEUTRAL, fx);
        return Some(worn(e, held, creative));
    }
    None
}

// Wax, scrape and the carried item of a copper golem, like CopperGolem mobInteract.
fn golem_click(
    p: &crate::game::GameEntity,
    e: &mut crate::game::GameEntity,
    held: &magnetite_protocol::types::ItemStack,
    creative: bool,
    fx: &mut Vec<Effect>,
) -> Option<Held> {
    use magnetite_entity::GameOp;
    use magnetite_entity::mob::equip::MAINHAND;
    if held.is_empty() {
        let carried = e.equipment(MAINHAND);
        if carried.is_empty() {
            return None;
        }
        // The golem tosses what it carries to the player, like BehaviorUtils throwItem.
        let from = Vec3::new(e.pos.x, e.pos.y + e.eye_height() - 0.3, e.pos.z);
        let mut it =
            magnetite_entity::new_item(0, from, carried, None, 10, magnetite_entity::entity_rng());
        let d = p.pos - e.pos;
        let len = d.length();
        if len > 1.0e-4 {
            it.vel = d * (0.3 / len);
        }
        fx.push(Effect::Spawn(Box::new(it)));
        e.set_equipment(MAINHAND, magnetite_protocol::types::ItemStack::empty());
        return Some(Held::Keep);
    }
    let pos = block_pos(e);
    let antenna = e.equipment(magnetite_entity::mob::equip::SADDLE);
    if item_named(held, "minecraft:shears")
        && !antenna.is_empty()
        && magnetite_block::items::stack::item_in_tag(
            "minecraft:shearable_from_copper_golem",
            antenna.item,
        )
    {
        gear_sound(e, "minecraft:entity.copper_golem.shear", 7, fx);
        e.set_equipment(
            magnetite_entity::mob::equip::SADDLE,
            magnetite_protocol::types::ItemStack::empty(),
        );
        let at = e.pos + Vec3::new(0.0, 1.5, 0.0);
        let it =
            magnetite_entity::new_item(0, at, antenna, None, 10, magnetite_entity::entity_rng());
        fx.push(Effect::Spawn(Box::new(it)));
        crate::gameevents::emit(
            fx,
            magnetite_entity::gameevent::GameEvent::Shear,
            e.pos.to_array(),
            Some(p.id),
        );
        return Some(worn(e, held, creative));
    }
    let axe = magnetite_block::items::stack::item_in_tag("minecraft:axes", held.item);
    if item_named(held, "minecraft:honeycomb") && !e.golem_waxed() {
        e.set_golem_waxed(true);
        fx.push(Effect::Game(GameOp::LevelEvent {
            event: 3003,
            pos,
            data: 0,
        }));
        // The wax sound comes from the middle of the block, like playSound at a block.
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
        return Some(worn(e, held, creative));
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
        return Some(worn(e, held, creative));
    }
    None
}

// Wolf armor goes on by hand and scutes mend it, like Wolf mobInteract.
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
    if magnetite_entity::is_breeding_food("wolf", item) && health < max || item.ends_with("_dye") {
        return None;
    }
    let body_slot = magnetite_entity::item_info::default_component(held, "equippable")
        .filter(|v| v.get("slot").and_then(serde_json::Value::as_str) == Some("body"))
        .is_some_and(|v| match v.get("allowed_entities") {
            Some(serde_json::Value::String(s)) => s == "minecraft:wolf",
            Some(serde_json::Value::Array(l)) => {
                l.iter().any(|x| x.as_str() == Some("minecraft:wolf"))
            }
            _ => true,
        });
    if body_slot && e.equipment(BODY).is_empty() && !baby {
        let mut one = held.clone();
        one.count = 1;
        e.set_equipment(BODY, one);
        let sound = magnetite_entity::item_info::default_component(held, "equippable")
            .and_then(|v| v.get("equip_sound"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("minecraft:item.armor.equip_generic")
            .to_owned();
        gear_sound(e, &sound, magnetite_entity::NEUTRAL, fx);
        return Some(Held::Consume);
    }
    if e.repair_wolf_armor(held, fx) {
        // Mending always takes the scute, like the shrink of vanilla.
        let mut left = held.clone();
        left.count -= 1;
        return Some(Held::Replace(left));
    }
    None
}

/// A player uses an item on a mob, gear uses first. None when the click is not gear.
pub(crate) fn click(
    p: &crate::game::GameEntity,
    e: &mut crate::game::GameEntity,
    held: &magnetite_protocol::types::ItemStack,
    sneaking: bool,
    creative: bool,
    fx: &mut Vec<Effect>,
) -> Option<Held> {
    if item_named(held, "minecraft:shears")
        && !sneaking
        && let Some(h) = shear_gear(p, e, held, creative, fx)
    {
        return Some(h);
    }
    match e.mob()?.x.name {
        "copper_golem" => golem_click(p, e, held, creative, fx),
        "wolf" => wolf_click(p, e, held, fx),
        _ => None,
    }
}

#[cfg(test)]
#[path = "mob_gear_tests.rs"]
mod tests;

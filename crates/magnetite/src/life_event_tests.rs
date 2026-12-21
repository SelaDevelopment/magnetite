// Events about players and their items through the fake hooks.

use super::*;
use crate::entities::TileOut;
use crate::game::test_server::{TestServer, on_tile};
use magnetite_entity::plugin_hooks::{CANCELLED, fake};
use magnetite_entity::{DamageSource, Effect, Rng, new_item};
use magnetite_inventory::stack::item_id;

fn server(name: &str) -> (TestServer, i32) {
    let mut s = TestServer::new(name);
    crate::cmd_host::bounds_tests::load_square(&mut s.game, 1);
    s.join(0, 1, false);
    s.tick();
    let id = *s.game.views.keys().next().unwrap();
    (s, id)
}

fn stack(name: &str) -> ItemStack {
    ItemStack::new(item_id(name), 1)
}

// The payloads of one event among everything fired since the last call.
fn fired(kind: u16) -> Vec<Vec<u8>> {
    let all = fake::fired();
    all.into_iter()
        .filter(|f| f.0 == kind)
        .map(|f| f.1)
        .collect()
}

#[test]
fn only_leaving_the_ground_upward_is_a_jump() {
    let (mut s, id) = server("event-jump");
    let e = s.game.entities.get_mut(id).unwrap();
    let up = [e.pos.x, e.pos.y + 0.4, e.pos.z];
    let down = [e.pos.x, e.pos.y - 0.4, e.pos.z];
    e.player_mut().unwrap().survival.last_ground = true;
    e.on_ground = false;
    fake::listen();
    fake::answer_with(ids::PLAYER_JUMP, CANCELLED, |p| {
        p.vec([1.0, 2.0, 3.0]);
    });
    assert_eq!(jump(e, up), Some([1.0, 2.0, 3.0]));
    let mut r = fake::read(&fired(ids::PLAYER_JUMP)[0]);
    assert_eq!(r.int(), Some(id));
    assert_eq!(r.double(), Some(e.pos.x));
    // Walking off an edge.
    assert_eq!(jump(e, down), None);
    e.on_ground = true;
    assert_eq!(jump(e, up), None);
    e.on_ground = false;
    e.player_mut().unwrap().survival.last_ground = false;
    assert_eq!(jump(e, up), None);
    assert!(fired(ids::PLAYER_JUMP).is_empty());
    fake::clear_answers();
}

#[test]
fn gear_changes_name_the_changed_slots_once() {
    let (mut s, id) = server("event-gear");
    let e = s.game.entities.get_mut(id).unwrap();
    crate::player_equip::tell(e);
    fake::listen();
    fake::fired();
    e.player_mut().unwrap().inventory.slots[39] = stack("minecraft:diamond_helmet");
    crate::player_equip::tell(e);
    crate::player_equip::tell(e);
    let seen = fired(ids::EQUIPMENT);
    assert_eq!(seen.len(), 1);
    let mut r = fake::read(&seen[0]);
    assert_eq!(r.int(), Some(id));
    assert_eq!(r.str().as_deref(), Some("minecraft:player"));
    r.double();
    r.double();
    r.double();
    assert_eq!((r.int(), r.int()), (Some(1), Some(5)));
    assert!(r.item().unwrap().is_empty());
    assert_eq!(r.item().unwrap().item, item_id("minecraft:diamond_helmet"));
}

fn kill(s: &mut TestServer, id: i32) -> Vec<Effect> {
    let tick = s.game.tick;
    let mut rng = magnetite_entity::Rng::new(1);
    let board = magnetite_command::score::Scoreboard::default();
    crate::survival::damage::apply_queued(
        (&mut s.game.entities, &board),
        id,
        DamageSource::named("generic"),
        1000.0,
        tick + 100,
        &mut rng,
    )
}

#[test]
fn plugins_save_players_and_take_totems_away() {
    let (mut s, id) = server("event-totem");
    fake::listen();
    fake::answer(ids::RESURRECT, vec![0]);
    kill(&mut s, id);
    let e = s.game.entities.get_mut(id).unwrap();
    assert!(!e.dead, "a plugin saved a player without a totem");
    let mut r = fake::read(&fired(ids::RESURRECT)[0]);
    r.int();
    r.str();
    r.double();
    r.double();
    r.double();
    assert_eq!(r.int(), Some(-1));
    let st = crate::survival::state(e).unwrap();
    assert_eq!(st.health, 1.0);
    st.invul = 0;
    let p = e.player_mut().unwrap();
    p.inventory.slots[40] = stack("minecraft:totem_of_undying");
    fake::answer(ids::RESURRECT, vec![CANCELLED]);
    s.game.tick += 200;
    kill(&mut s, id);
    let e = s.game.entities.get_mut(id).unwrap();
    assert!(e.dead, "a cancelled event lets the player die");
    assert!(!fired(ids::RESURRECT).is_empty());
    fake::clear_answers();
}

#[test]
fn plugins_change_and_refuse_sheared_drops() {
    let (mut s, id) = server("event-shear");
    let cow = s.game.summon("minecraft:sheep", [2.5, 100.0, 2.5]).unwrap();
    let e = s.game.entities.get_mut(cow).unwrap();
    let mut rng = magnetite_entity::Rng::new(5);
    let tool = stack("minecraft:shears");
    let drops = crate::dispense_entity::shear_drops(e, &tool, &mut rng);
    assert!(!drops.is_empty() && drops.iter().all(|d| !d.is_empty()));
    fake::listen();
    let gold = stack("minecraft:gold_ingot");
    fake::answer_with(ids::SHEAR, 0, |p| {
        p.int(1).item(&gold);
    });
    assert_eq!(shear((id, 0), e, &tool, drops.clone()), Some(vec![gold]));
    fake::answer(ids::SHEAR, vec![CANCELLED]);
    assert_eq!(shear((id, 0), e, &tool, drops), None);
    assert_eq!(fired(ids::SHEAR).len(), 2);
    fake::clear_answers();
}

#[test]
fn forced_spawn_points_last_and_plugins_move_them() {
    let (mut s, id) = server("event-spawn");
    let point = |pos| SpawnPoint {
        pos,
        angle: 90.0,
        pitch: 5.0,
        forced: true,
        dim: 0,
    };
    let free = Some(point([3, 120, 4]));
    let spot = s.game.own_spot(free.as_ref().unwrap()).unwrap();
    assert_eq!((spot.pos, spot.yaw), ([3.5, 120.1, 4.5], 90.0));
    fake::listen();
    fake::answer_with(ids::SET_SPAWN, 0, |p| {
        p.int(1)
            .int(0)
            .vec([7.0, 80.0, 9.0])
            .double(45.0)
            .double(-20.0)
            .int(1)
            .str("");
    });
    let change = set_spawn(id, "COMMAND", free.clone(), false).unwrap();
    let point_now = change.point.unwrap();
    assert_eq!((point_now.pos, point_now.pitch), ([7, 80, 9], -20.0));
    assert!(change.notice.is_none());
    fake::answer(ids::SET_SPAWN, vec![CANCELLED]);
    assert!(set_spawn(id, "BED", free, true).is_none());
    fake::clear_answers();
    // A point in another world or without its bed is lost on respawn.
    let mut far = point([3, 120, 4]);
    far.dim = 1;
    assert!(s.game.own_spot(&far).is_none());
    let mut bed = point([3, 120, 4]);
    bed.forced = false;
    assert!(s.game.own_spot(&bed).is_none());
    let e = s.game.entities.get_mut(id).unwrap();
    crate::survival::state(e).unwrap().spawn = Some(bed);
    fake::answer(ids::SET_SPAWN, vec![CANCELLED]);
    lose_spawn(e);
    assert!(crate::survival::state(e).unwrap().spawn.is_some());
    fake::clear_answers();
    lose_spawn(e);
    assert!(crate::survival::state(e).unwrap().spawn.is_none());
}

#[test]
fn letting_go_of_an_item_tells_its_ticks() {
    fake::listen();
    fake::fired();
    stop_using(7, &stack("minecraft:bow"), 15);
    let mut r = fake::read(&fired(ids::STOP_USING)[0]);
    assert_eq!(r.int(), Some(7));
    assert_eq!(r.item().unwrap().item, item_id("minecraft:bow"));
    assert_eq!(r.int(), Some(15));
}

#[test]
fn plugins_move_and_refuse_what_a_player_picks() {
    let item = stack("minecraft:stone");
    let what = Pick::Block([1, 64, 1], false);
    assert_eq!(pick(7, what, &item, 3, Some(20)), Some((3, Some(20))));
    fake::listen();
    assert_eq!(pick(7, what, &item, 3, Some(20)), Some((3, Some(20))));
    fake::answer_with(ids::PICK, 0, |p| {
        p.int(8).int(-1);
    });
    assert_eq!(pick(7, what, &item, 3, Some(20)), Some((8, None)));
    // A slot outside the hotbar changes nothing.
    fake::answer_with(ids::PICK, 0, |p| {
        p.int(40).int(99);
    });
    let pig = Pick::Entity((5, "minecraft:pig", [1.0; 3]), true);
    assert_eq!(pick(7, pig, &item, 3, Some(20)), Some((3, None)));
    fake::answer(ids::PICK, vec![CANCELLED]);
    assert_eq!(pick(7, what, &item, 3, None), None);
    fake::clear_answers();
}

#[test]
fn plugins_choose_what_a_broken_block_drops() {
    let drop = |id: i32| {
        new_item(
            id,
            Vec3::ZERO,
            stack("minecraft:stone"),
            None,
            10,
            Rng::new(1),
        )
    };
    fake::listen();
    let gold = stack("minecraft:gold_ingot");
    fake::answer_with(ids::BLOCK_DROPS, 0, |p| {
        p.int(2).int(22).item(&gold).int(99).item(&gold);
    });
    let left = block_drops(7, [1, 64, 1], 1, vec![drop(21), drop(22)]);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, 22);
    assert_eq!(left[0].item().unwrap().stack, gold);
    fake::answer(ids::BLOCK_DROPS, vec![CANCELLED]);
    assert!(block_drops(7, [1, 64, 1], 1, vec![drop(21)]).is_empty());
    fake::clear_answers();
}

#[test]
fn plugins_change_and_stop_a_cooldown() {
    let pearl = "minecraft:ender_pearl";
    assert_eq!(cooldown(7, pearl, pearl, 20), Some(20));
    fake::listen();
    fake::answer_with(ids::COOLDOWN, 0, |p| {
        p.int(-5);
    });
    assert_eq!(cooldown(7, pearl, pearl, 20), Some(0));
    fake::answer(ids::COOLDOWN, vec![CANCELLED]);
    assert_eq!(cooldown(7, pearl, pearl, 20), None);
    fake::clear_answers();
}

// Uses the held item on a mob while plugins may refuse to dye it.
fn click(s: &mut TestServer, id: i32, mob: i32, refuse: bool) {
    on_tile(s, id, &|lease, shared| {
        if refuse {
            fake::listen();
            fake::answer(ids::DYE, vec![CANCELLED]);
        }
        // Safe because the test runs this one tile alone.
        let p = unsafe { shared.entities.get_unchecked(id) }.expect("player");
        let mut out = TileOut::new(2, lease.tile());
        crate::mobs::interact(lease, shared, p, mob, &mut out.effects);
        fake::clear_answers();
    });
}

fn hold(s: &mut TestServer, id: i32, name: &str) {
    let sim = s.game.entities.get_mut(id).unwrap().player_mut().unwrap();
    let slot = sim.inventory.selected;
    sim.inventory.slots[slot] = ItemStack::new(item_id(name), 4);
}

#[test]
fn owners_dye_the_collars_of_their_pets() {
    use magnetite_data::entity_data::wolf;
    use magnetite_protocol::types::MetaValue;
    let (mut s, id) = server("event-collar");
    let (at, owner) = {
        let p = s.game.entities.get(id).unwrap();
        (p.pos.to_array(), p.uuid)
    };
    let pet = s.game.summon("minecraft:wolf", at).unwrap();
    let collar = |s: &mut TestServer| {
        let e = s.game.entities.get(pet).unwrap();
        match e.meta.get(wolf::DATA_COLLAR_COLOR.index) {
            Some(MetaValue::Int(c)) => *c,
            _ => 14,
        }
    };
    hold(&mut s, id, "minecraft:blue_dye");
    click(&mut s, id, pet, false);
    assert_eq!(collar(&mut s), 14, "a wild wolf has no collar");
    let e = s.game.entities.get_mut(pet).unwrap();
    assert!(e.tame(id));
    e.set_owner_uuid(owner);
    click(&mut s, id, pet, true);
    assert_eq!(collar(&mut s), 14);
    click(&mut s, id, pet, false);
    assert_eq!(collar(&mut s), 11);
}

// Uses the held item on a mob while plugins answer one event with these bytes.
fn use_on(s: &mut TestServer, id: i32, mob: i32, kind: u16, answer: &[u8]) -> Vec<Vec<u8>> {
    let seen = std::sync::Mutex::new(Vec::new());
    on_tile(s, id, &|lease, shared| {
        fake::listen();
        fake::answer(kind, answer.to_vec());
        // Safe because the test runs this one tile alone.
        let p = unsafe { shared.entities.get_unchecked(id) }.expect("player");
        let mut out = TileOut::new(2, lease.tile());
        crate::mobs::interact(lease, shared, p, mob, &mut out.effects);
        seen.lock().unwrap().extend(fired(kind));
        fake::clear_answers();
    });
    seen.into_inner().unwrap()
}

fn held(s: &mut TestServer, id: i32) -> ItemStack {
    let sim = s.game.entities.get_mut(id).unwrap().player_mut().unwrap();
    sim.inventory.slots[sim.inventory.selected].clone()
}

#[test]
fn feeding_asks_before_an_animal_falls_in_love() {
    let (mut s, id) = server("event-love");
    let at = s.game.entities.get(id).unwrap().pos.to_array();
    let cow = s.game.summon("minecraft:cow", at).unwrap();
    let love = |s: &mut TestServer| s.game.ent(cow).unwrap().mob().unwrap().x.love;
    hold(&mut s, id, "minecraft:wheat");
    let seen = use_on(&mut s, id, cow, ids::LOVE_MODE, &[CANCELLED]);
    assert_eq!(seen.len(), 1);
    assert_eq!(love(&mut s), 0);
    assert_eq!(held(&mut s, id).count, 3, "the food is eaten all the same");
    let mut ticks = vec![0];
    ticks.extend(90i32.to_le_bytes());
    use_on(&mut s, id, cow, ids::LOVE_MODE, &ticks);
    assert_eq!(love(&mut s), 90);
    assert_eq!(held(&mut s, id).count, 2);
    // The cow remembers who fed it.
    let uuid = s.game.ent(id).unwrap().uuid;
    let fed = s.game.ent(cow).unwrap();
    assert_eq!(fed.love_cause(), Some(uuid));
    let saved = magnetite_entity::nbt::entity_state_nbt(fed);
    assert!(saved.contains_key("LoveCause"));
}

#[test]
fn flint_and_steel_and_fire_charges_light_creepers() {
    let (mut s, id) = server("event-creeper");
    let at = s.game.entities.get(id).unwrap().pos.to_array();
    let creeper = s.game.summon("minecraft:creeper", at).unwrap();
    let lit = |s: &mut TestServer| s.game.ent(creeper).unwrap().mob().unwrap().x.ignited;
    hold(&mut s, id, "minecraft:stick");
    assert!(use_on(&mut s, id, creeper, ids::CREEPER_IGNITE, &[0]).is_empty());
    hold(&mut s, id, "minecraft:fire_charge");
    let seen = use_on(&mut s, id, creeper, ids::CREEPER_IGNITE, &[CANCELLED]);
    assert_eq!(seen.len(), 1);
    assert!(!lit(&mut s));
    assert_eq!(held(&mut s, id).count, 3);
    let sim = s.game.entities.get_mut(id).unwrap().player_mut().unwrap();
    let slot = sim.inventory.selected;
    sim.inventory.slots[slot] = stack("minecraft:flint_and_steel");
    use_on(&mut s, id, creeper, ids::CREEPER_IGNITE, &[]);
    assert!(lit(&mut s));
    assert_eq!(magnetite_entity::item_info::damage(&held(&mut s, id)), 1);
}

#[test]
fn every_game_mode_change_asks_with_its_cause() {
    let (mut s, id) = server("event-mode");
    let mode = |s: &mut TestServer| {
        let e = s.game.entities.get(id).unwrap();
        e.player().unwrap().game_mode
    };
    fake::listen();
    fake::fired();
    s.game.run_command(Some(id), "gamemode creative @s");
    s.game.run_command(None, "gamemode creative @a");
    s.game.enforce_game_mode(Some(GameMode::Adventure));
    let asked: Vec<(Option<i32>, Option<i32>, Option<String>)> = fired(ids::GAME_MODE)
        .iter()
        .map(|p| {
            let mut r = fake::read(p);
            (r.int(), r.int(), r.str())
        })
        .collect();
    let ask = |mode: GameMode, cause: &str| {
        let mode = i32::from(mode.id());
        (Some(id), Some(mode), Some(cause.to_owned()))
    };
    let last = asked.last();
    assert_eq!(last, Some(&ask(GameMode::Adventure, "DEFAULT_GAMEMODE")));
    assert!(asked.contains(&ask(GameMode::Creative, "COMMAND")));
    assert_eq!(mode(&mut s), GameMode::Adventure);
    fake::answer_with(ids::GAME_MODE, CANCELLED, |p| {
        p.str("\"not now\"");
    });
    let refused = s.game.change_game_mode(id, GameMode::Creative, "PLUGIN");
    assert_eq!(
        refused,
        ModeChange::Refused(Some(Component::text("not now")))
    );
    assert_eq!(mode(&mut s), GameMode::Adventure);
    fake::clear_answers();
}

// Triggers of a running game seen through the vanilla advancements they earn.

use super::Arg;
use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{held, hold};
use crate::mob_world::tests::world as open;
use magnetite_entity::enchant_fx::{enchanted_stack, set_damage};
use magnetite_entity::{Effect, Pickup, Rng, Vec3, shoot_arrow, spawned};
use magnetite_inventory::stack::make;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{EntityHand, Inbound, MovePlayer, UseItem, UseItemOn};
use magnetite_protocol::types::{BlockPos, ItemStack};

// A world without natural spawns and the height of its ground.
fn world(name: &str) -> (TestServer, i32, f64) {
    let (mut s, id, y) = open(name);
    // The client confirmed the join teleport.
    if let Some(p) = s.game.entities.get_mut(id).and_then(|e| e.player_mut()) {
        p.awaiting_teleport = None;
    }
    (s, id, f64::from(y))
}

fn mob(s: &mut TestServer, kind: &str, at: Vec3) -> i32 {
    s.game.summon(kind, at.to_array()).expect("a mob")
}

fn earned(s: &mut TestServer, name: &str) -> bool {
    let line = format!("execute if entity @a[advancements={{{name}}}]");
    s.game.run_console_capture(&line).1.contains("passed")
}

fn run(s: &mut TestServer, line: &str) -> String {
    s.game.run_console_capture(line).1
}

// Puts a packet of the player into its queue.
fn other(s: &TestServer, id: i32, packet: &impl Packet) {
    let bytes = packet.to_bytes();
    let mut r = bytes.as_slice();
    let kind = magnetite_protocol::read_varint(&mut r).expect("an id");
    let link = &s.game.views[&id].link;
    link.inbound.push(Inbound::Other(kind, r.to_vec()));
}

fn click(s: &mut TestServer, id: i32, [x, y, z]: [i32; 3]) {
    let packet = UseItemOn {
        hand: 0,
        pos: BlockPos { x, y, z },
        face: 1,
        click_x: 0.5,
        click_y: 1.0,
        click_z: 0.5,
        inside: false,
        world_border: false,
        sequence: 1,
    };
    other(s, id, &packet);
    s.tick();
    s.tick();
}

// Takes the facts of the events waiting for a trigger.
fn facts(s: &mut TestServer, id: i32, trigger: &str) -> Vec<Vec<(&'static str, Arg)>> {
    let e = s.game.entities.get_mut(id).expect("a player");
    let p = e.player_mut().expect("a player");
    let all = std::mem::take(&mut p.adv.pending);
    let of = all.into_iter().filter(|e| e.trigger == trigger);
    of.map(|e| e.args).collect()
}

fn listen(s: &mut TestServer, id: i32, trigger: &str) {
    let e = s.game.entities.get_mut(id).expect("a player");
    let p = e.player_mut().expect("a player");
    p.adv.listen.insert(trigger.to_owned());
}

#[test]
fn water_around_the_player_counts() {
    let (mut s, _, y) = world("trigger-water");
    let (y, boat) = (y as i32, "recipes/transportation/oak_boat={in_water=true}");
    s.tick();
    assert!(!earned(&mut s, boat));
    run(&mut s, "execute at @a run setblock ~ ~ ~ water");
    (0..3).for_each(|_| s.tick());
    assert!(earned(&mut s, boat), "in water at {y}");
}

#[test]
fn new_items_count_once_they_are_in_the_inventory() {
    let (mut s, _, _) = world("trigger-inventory");
    s.tick();
    run(&mut s, "give @a cobblestone");
    s.tick();
    s.tick();
    assert!(earned(&mut s, "story/mine_stone=true"));
    assert!(!earned(&mut s, "story/lava_bucket=true"));
}

#[test]
fn clicks_count_with_the_block_they_hit() {
    let (mut s, id, y) = world("trigger-clicks");
    let p = s.game.ent(id).expect("a player").pos;
    let at = [p.x.floor() as i32 + 1, y as i32, p.z.floor() as i32];
    let [x, y, z] = at;
    run(&mut s, &format!("setblock {x} {y} {z} copper_block"));
    hold(&mut s, id, make("honeycomb", 1));
    click(&mut s, id, at);
    assert!(held(&mut s, id).is_empty(), "the wax is used");
    assert!(earned(&mut s, "husbandry/wax_on=true"));
    run(&mut s, &format!("setblock {x} {y} {z} farmland"));
    hold(&mut s, id, make("beetroot_seeds", 1));
    click(&mut s, id, at);
    assert!(earned(&mut s, "husbandry/plant_seed={beetroots=true}"));
    assert!(!earned(&mut s, "husbandry/plant_seed={wheat=true}"));
}

#[test]
fn arrows_count_for_who_shot_them() {
    let (mut s, id, y) = world("trigger-arrow");
    let cow = mob(&mut s, "minecraft:cow", Vec3::new(8.5, y, 8.5));
    let at = s.game.entities.get(cow).expect("a cow").pos;
    let mut arrow = shoot_arrow(
        0,
        "minecraft:arrow",
        at + Vec3::new(0.0, 4.0, 0.0),
        Vec3::new(0.0, -1.0, 0.0),
        1.5,
        0.0,
        Some(id),
        true,
        Pickup::Yes,
        false,
        Rng::new(4),
    );
    arrow.shot_from(&enchanted_stack("bow", &[]), None);
    s.game.add_entity(spawned(arrow));
    (0..4).for_each(|_| s.tick());
    assert!(earned(&mut s, "adventure/shoot_arrow=true"));
    assert!(!earned(&mut s, "adventure/throw_trident=true"));
}

#[test]
fn a_bolt_near_a_villager_counts() {
    let (mut s, _, y) = world("trigger-lightning");
    mob(&mut s, "minecraft:villager", Vec3::new(15.5, y, 10.5));
    let rod = format!("setblock 10 {} 10 lightning_rod", y as i32);
    run(&mut s, &rod);
    let top = [10.5, y + 1.0, 10.5];
    s.game
        .summon("minecraft:lightning_bolt", top)
        .expect("bolt");
    (0..30).for_each(|_| s.tick());
    let name = "adventure/lightning_rod_with_villager_no_fire=true";
    assert!(earned(&mut s, name));
}

#[test]
fn a_spyglass_sees_the_parrot_it_points_at() {
    let (mut s, id, y) = world("trigger-spyglass");
    let p = s.game.ent(id).expect("a player").pos;
    run(&mut s, "execute as @a at @s run tp @s ~ ~ ~ 0 0");
    let at = Vec3::new(p.x, y + 1.2, p.z + 5.0);
    let parrot = mob(&mut s, "minecraft:parrot", at);
    let still = "data merge entity @e[type=parrot,limit=1] {NoAI:1b,NoGravity:1b}";
    run(&mut s, still);
    s.game.teleport_entity(parrot, at);
    hold(&mut s, id, make("spyglass", 1));
    let packet = UseItem {
        hand: EntityHand::Main,
        sequence: 1,
        yaw: 0.0,
        pitch: 0.0,
    };
    other(&s, id, &packet);
    (0..5).for_each(|_| s.tick());
    assert!(earned(&mut s, "adventure/spyglass_at_parrot=true"));
    assert!(!earned(&mut s, "adventure/spyglass_at_ghast=true"));
}

#[test]
fn a_worn_tool_tells_what_is_left() {
    let trigger = "minecraft:item_durability_changed";
    let (mut s, id, _) = world("trigger-wear");
    listen(&mut s, id, trigger);
    let mut pick: ItemStack = make("wooden_pickaxe", 1);
    set_damage(&mut pick, 10);
    hold(&mut s, id, pick);
    let e = s.game.entities.get_mut(id).expect("a player");
    let mut item = e.player().expect("a player").inventory.slots[0].clone();
    let mut fx: Vec<Effect> = Vec::new();
    crate::wear::hurt(e, &mut item, 2, "mainhand", &mut fx);
    s.game.apply_effects(fx);
    let all = facts(&mut s, id, trigger);
    let [one] = &all[..] else {
        panic!("{} events", all.len());
    };
    let num = |name: &str| {
        one.iter().find_map(|(k, v)| match v {
            Arg::Num(n) if *k == name => Some(*n),
            _ => None,
        })
    };
    assert_eq!((num("durability"), num("delta")), (Some(47.0), Some(-2.0)));
}

#[test]
fn credits_always_lead_from_the_end_to_the_overworld() {
    let trigger = "minecraft:changed_dimension";
    let (mut s, id, _) = world("trigger-credits");
    listen(&mut s, id, trigger);
    let e = s.game.entities.get_mut(id).expect("a player");
    e.player_mut().expect("a player").travel.won_game = true;
    facts(&mut s, id, trigger);
    crate::dimension::request(crate::dimension::Request::CreditsDone(id));
    s.game.dimension_requests();
    let all = facts(&mut s, id, trigger);
    let [one] = &all[..] else {
        panic!("{} events", all.len());
    };
    let name = |key: &str| {
        one.iter().find_map(|(k, v)| match v {
            Arg::Str(s) if *k == key => Some(s.clone()),
            _ => None,
        })
    };
    assert_eq!(name("from").as_deref(), Some("minecraft:the_end"));
    assert_eq!(name("to").as_deref(), Some("minecraft:overworld"));
}

#[test]
fn a_catalyst_counts_for_who_made_the_kill() {
    let (mut s, id, y) = world("trigger-catalyst");
    let catalyst = format!("setblock 9 {} 9 sculk_catalyst", y as i32 - 1);
    run(&mut s, &catalyst);
    mob(&mut s, "minecraft:cow", Vec3::new(8.5, y, 8.5));
    s.tick();
    let name = s.game.views[&id].link.profile.name.clone();
    let kill = "damage @e[type=cow,limit=1] 100 player_attack by";
    run(&mut s, &format!("{kill} {name}"));
    (0..4).for_each(|_| s.tick());
    let near = "adventure/kill_mob_near_sculk_catalyst=true";
    assert!(earned(&mut s, near));
}

#[test]
fn landing_softly_near_a_sensor_counts() {
    let (mut s, id, y) = world("trigger-sensor");
    let p = s.game.ent(id).expect("a player").pos;
    let (x, z) = (p.x.floor() as i32 + 2, p.z.floor() as i32);
    run(
        &mut s,
        &format!("setblock {x} {} {z} sculk_sensor", y as i32),
    );
    (0..20).for_each(|_| s.tick());
    let quiet = "adventure/avoid_vibration=true";
    assert!(!earned(&mut s, quiet));
    let link = s.game.views[&id].link.clone();
    link.inbound.push(Inbound::PlayerInput(32));
    s.tick();
    for up in [0.42, 0.75, 1.0, 1.17, 1.24, 1.17, 1.0, 0.75, 0.42, 0.0] {
        link.inbound.push(Inbound::Move(MovePlayer {
            pos: Some([p.x, p.y + up, p.z]),
            rot: None,
            on_ground: up == 0.0,
            horizontal_collision: false,
        }));
        s.tick();
    }
    s.tick();
    assert!(earned(&mut s, quiet));
}

#[test]
fn gold_thrown_to_a_piglin_counts_for_the_thrower() {
    let (mut s, id, y) = world("trigger-piglin");
    let calm = "summon piglin 8.5 ~ 8.5 {IsImmuneToZombification:1b}";
    run(&mut s, &calm.replace('~', &y.to_string()));
    let uuid = s.game.ent(id).expect("a player").uuid;
    let (a, b) = uuid.as_u64_pair();
    let thrower = [(a >> 32) as i32, a as i32, (b >> 32) as i32, b as i32];
    let gold = format!(
        "summon item 8.5 {y} 8.5 {{Item:{{id:gold_ingot}},Thrower:[I;{},{},{},{}]}}",
        thrower[0], thrower[1], thrower[2], thrower[3]
    );
    run(&mut s, &gold);
    (0..40).for_each(|_| s.tick());
    assert!(earned(
        &mut s,
        "nether/distract_piglin={distract_piglin=true}"
    ));
}

#[test]
fn a_finished_beacon_counts_for_players_near_it() {
    let (mut s, _, y) = world("trigger-beacon");
    let y = y as i32;
    run(&mut s, &format!("fill 6 {y} 6 8 {y} 8 iron_block"));
    run(&mut s, &format!("setblock 7 {} 7 beacon", y + 1));
    (0..170).for_each(|_| s.tick());
    assert!(earned(&mut s, "nether/create_beacon=true"));
    assert!(!earned(&mut s, "nether/create_full_beacon=true"));
}

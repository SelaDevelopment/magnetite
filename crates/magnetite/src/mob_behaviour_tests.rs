// In process game checks of turtles, hoglins, ravagers and the mob drops rule, with no bots.

use super::test_server::TestServer;
use magnetite_command::rules::{Value, id as rule};
use magnetite_entity::{DamageSource, Effect, GameOp, Vec3};
use magnetite_nbt::{Compound, Tag};

fn state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).expect("block")
}

// A flat world with one player standing at spawn, and the feet level of the ground.
fn world(name: &str) -> (TestServer, i32, i32) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    for _ in 0..3 {
        s.game.tick_once();
    }
    s.drain();
    s.game
        .world
        .cmd
        .rules
        .set(rule::SPAWN_MOBS, Value::Bool(false));
    let id = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1].floor() as i32;
    (s, id, y)
}

fn fill(s: &mut TestServer, from: [i32; 3], to: [i32; 3], block: u32) {
    s.game.with_level(|l| {
        for x in from[0]..=to[0] {
            for y in from[1]..=to[1] {
                for z in from[2]..=to[2] {
                    magnetite_block::set_block(l, [x, y, z], block, 2);
                }
            }
        }
    });
}

fn count(s: &mut TestServer, kind: &str) -> usize {
    let ents = &mut s.game.entities;
    ents.ids()
        .into_iter()
        .filter(|&id| {
            ents.get(id)
                .is_some_and(|e| e.kind.name == kind && !e.removed)
        })
        .count()
}

fn items(s: &mut TestServer, item: &str) -> usize {
    let want = magnetite_data::registries::ITEM.id(item).expect("item") as i32;
    let ents = &mut s.game.entities;
    ents.ids()
        .into_iter()
        .filter(|&id| {
            ents.get(id)
                .is_some_and(|e| !e.removed && e.item().is_some_and(|i| i.stack.item == want))
        })
        .count()
}

#[test]
fn a_turtle_with_eggs_swims_home_and_lays_them() {
    let (mut s, _, y) = world("beh-turtle");
    let sp = s.game.spawn;
    let (cx, cz) = (sp[0].floor() as i32, sp[2].floor() as i32);
    // A pool two deep to the west and a sand beach level with the ground to the east.
    let home = [cx + 4, y, cz + 3];
    fill(
        &mut s,
        [cx - 14, y - 2, cz - 4],
        [cx - 1, y - 1, cz + 10],
        state("water"),
    );
    fill(
        &mut s,
        [cx, y - 1, home[2] - 3],
        [cx + 7, y - 1, home[2] + 3],
        state("sand"),
    );
    let mut nbt = Compound::new();
    nbt.insert("home_pos".into(), Tag::IntArray(home.to_vec()));
    nbt.insert("has_egg".into(), Tag::from(true));
    let start = [
        f64::from(cx) - 9.5,
        f64::from(y) - 2.0,
        f64::from(home[2]) + 0.5,
    ];
    let turtle = s
        .game
        .cmd_summon_with("minecraft:turtle", start, &nbt)
        .expect("turtle");
    let egg = magnetite_data::blocks::by_name("turtle_egg").expect("egg");
    let is_egg = |b: u32| (egg.first_state..egg.first_state + egg.state_count).contains(&b);
    let mut ashore = None;
    let mut laid = None;
    'ticks: for t in 0..6000 {
        s.game.tick_once();
        s.drain();
        let Some((x, wet)) = s.game.entities.get(turtle).map(|e| (e.pos.x, e.in_water)) else {
            panic!("the turtle is gone");
        };
        if ashore.is_none() && x >= f64::from(cx) && !wet {
            ashore = Some(t);
        }
        for x in cx..=cx + 7 {
            for z in home[2] - 3..=home[2] + 3 {
                if is_egg(s.game.bs([x, y, z])) {
                    laid = Some((t, [x, y, z]));
                    break 'ticks;
                }
            }
        }
    }
    let pos = s.game.entities.get(turtle).map(|e| e.pos);
    let (t, at) = laid.unwrap_or_else(|| panic!("no eggs, turtle at {pos:?}, ashore {ashore:?}"));
    assert!(ashore.is_some_and(|a| a < t), "it left the pool first");
    let carrying = s.game.entities.get(turtle).is_some_and(|e| e.has_egg());
    assert!(!carrying, "the eggs are laid at {at:?}");
    assert_eq!(
        s.game.bs([at[0], at[1] - 1, at[2]]),
        state("sand"),
        "on the sand"
    );
}

// A hit on a fresh survival player standing still, returns how its velocity changed.
fn hit_player(s: &mut TestServer, player: i32, attacker: i32, shield: bool) -> Vec3 {
    // A shield blocks five ticks after it went up.
    let tick = s.game.tick.max(10);
    let from = s.game.entities.get(attacker).expect("attacker").pos;
    let e = s.game.entities.get_mut(player).expect("player");
    e.vel = Vec3::ZERO;
    e.on_ground = true;
    // Facing the attacker, which stands to the south.
    e.yaw = 0.0;
    if let Some(st) = crate::survival::state(e) {
        st.invul = 0;
        st.health = 20.0;
    }
    if shield {
        crate::interact::raise_shield(e, tick - 10);
    }
    let src = DamageSource::mob_attack(attacker, from);
    let mut rng = magnetite_entity::Rng::new(5);
    let who = (&mut s.game.entities, &s.game.world.cmd.scoreboard);
    let fx = crate::survival::hurt_queued(who, player, src, 6.0, tick, &mut rng);
    s.game.apply_effects(fx);
    s.game.entities.get(player).expect("player").vel
}

#[test]
fn hoglins_throw_players_they_hit_or_that_block_them() {
    let (mut s, player, _) = world("beh-hoglin");
    let p = s.game.entities.get(player).expect("player").pos;
    let at = [p.x, p.y, p.z + 2.0];
    let zombie = s.game.summon("minecraft:zombie", at).expect("zombie");
    let hoglin = s.game.summon("minecraft:hoglin", at).expect("hoglin");
    let mut baby = Compound::new();
    baby.insert("Age".into(), Tag::Int(-24000));
    let piglet = s
        .game
        .cmd_summon_with("minecraft:hoglin", at, &baby)
        .expect("baby hoglin");

    // A plain hit only knocks back, an adult hoglin throws on top of that.
    let plain = hit_player(&mut s, player, zombie, false);
    let thrown = hit_player(&mut s, player, hoglin, false);
    let extra = thrown - plain;
    let side = (extra.x * extra.x + extra.z * extra.z).sqrt();
    assert!(
        (0.2 - 1e-6..0.7).contains(&side),
        "thrown sideways {extra:?}"
    );
    assert!(extra.y >= 0.0, "and up {extra:?}");
    let baby_hit = hit_player(&mut s, player, piglet, false);
    assert!(
        (baby_hit - plain).length() < 1e-9,
        "a baby only knocks back"
    );

    // A raised shield takes the hit, the zombie and the baby push nothing.
    assert_eq!(hit_player(&mut s, player, zombie, true), Vec3::ZERO);
    assert_eq!(hit_player(&mut s, player, piglet, true), Vec3::ZERO);
    let blocked = hit_player(&mut s, player, hoglin, true);
    let side = (blocked.x * blocked.x + blocked.z * blocked.z).sqrt();
    assert!(
        (0.2 - 1e-6..0.7).contains(&side),
        "the shield holder is thrown anyway {blocked:?}"
    );
    let hp = crate::survival::state(s.game.entities.get_mut(player).expect("player"))
        .map(|st| st.health);
    assert_eq!(hp, Some(20.0), "the shield took the damage");
}

#[test]
fn ravager_leaf_breaks_spare_blocks_that_changed() {
    let (mut s, _, y) = world("beh-leaves");
    let sp = s.game.spawn;
    let (cx, cz) = (sp[0].floor() as i32 + 3, sp[2].floor() as i32 + 3);
    let leaves = state("oak_leaves");
    fill(&mut s, [cx, y, cz], [cx + 1, y, cz], leaves);
    // The second block changed since the ravager saw it, it stays.
    let ops = vec![
        Effect::Game(GameOp::DestroyBlock {
            pos: [cx, y, cz],
            from: leaves,
            by: None,
        }),
        Effect::Game(GameOp::DestroyBlock {
            pos: [cx + 1, y, cz],
            from: state("birch_leaves"),
            by: None,
        }),
    ];
    s.game.apply_effects(ops);
    assert!(magnetite_data::blocks::is_air_state(s.game.bs([cx, y, cz])));
    assert_eq!(s.game.bs([cx + 1, y, cz]), leaves);
}

#[test]
fn the_mob_drops_rule_stops_scutes_and_breeding_experience() {
    let (mut s, _, y) = world("beh-drops");
    let sp = s.game.spawn;
    let at = [sp[0] + 4.0, f64::from(y), sp[2] + 4.0];
    s.game
        .world
        .cmd
        .rules
        .set(rule::MOB_DROPS, Value::Bool(false));
    let mut shed = Compound::new();
    shed.insert("scute_time".into(), Tag::Int(2));
    s.game
        .cmd_summon_with("minecraft:armadillo", at, &shed)
        .expect("armadillo");
    let mut young = Compound::new();
    young.insert("Age".into(), Tag::Int(-3));
    s.game
        .cmd_summon_with("minecraft:turtle", at, &young)
        .expect("turtle");
    for _ in 0..10 {
        s.game.tick_once();
    }
    assert_eq!(items(&mut s, "armadillo_scute"), 0, "no shedding");
    assert_eq!(items(&mut s, "turtle_scute"), 0, "no scute on growing up");

    // Breeding still gives eggs to a turtle but no experience.
    let mut love = Compound::new();
    love.insert("InLove".into(), Tag::Int(600));
    let a = s
        .game
        .cmd_summon_with("minecraft:turtle", at, &love)
        .expect("turtle");
    let b = s
        .game
        .cmd_summon_with("minecraft:turtle", at, &love)
        .expect("turtle");
    let orbs = count(&mut s, "minecraft:experience_orb");
    s.game.breed(a, b);
    assert!(s.game.entities.get(a).expect("turtle").has_egg());
    assert_eq!(count(&mut s, "minecraft:experience_orb"), orbs);

    // With the rule back on the armadillo sheds at once.
    s.game
        .world
        .cmd
        .rules
        .set(rule::MOB_DROPS, Value::Bool(true));
    for _ in 0..3 {
        s.game.tick_once();
    }
    assert_eq!(items(&mut s, "armadillo_scute"), 1, "it sheds once allowed");
}

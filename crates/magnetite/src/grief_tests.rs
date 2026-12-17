// In process game checks of mobs changing blocks.

use crate::game::test_server::TestServer;
use magnetite_command::rules::{Value, id as rule};
use magnetite_entity::mob::grief::{Grief, carried_block, set_carried_block};
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_entity::{DamageSource, GameOp};
use magnetite_protocol::types::ItemStack;

fn state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).expect("block")
}

fn with(name: &str, props: &[(&str, &str)]) -> u32 {
    magnetite_data::blocks::by_name(name)
        .and_then(|b| b.state_with(props))
        .expect("state")
}

// A flat world with one player at spawn.
fn world(name: &str) -> (TestServer, i32, [i32; 3]) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    s.drain();
    s.game
        .world
        .cmd
        .rules
        .set(rule::SPAWN_MOBS, Value::Bool(false));
    let id = *s.game.views.keys().next().expect("player");
    let sp = s.game.spawn;
    let at = [
        sp[0].floor() as i32,
        sp[1].floor() as i32,
        sp[2].floor() as i32,
    ];
    (s, id, at)
}

fn put(s: &mut TestServer, p: [i32; 3], block: u32) {
    s.game.with_level(|l| {
        magnetite_block::set_block(l, p, block, 2);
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

fn items(s: &mut TestServer, item: &str) -> i32 {
    let want = magnetite_data::registries::ITEM.id(item).expect("item") as i32;
    let ents = &mut s.game.entities;
    ents.ids()
        .into_iter()
        .filter_map(|id| {
            let e = ents.get(id)?;
            let i = e.item()?;
            (!e.removed && i.stack.item == want).then_some(i.stack.count)
        })
        .sum()
}

fn grief(s: &mut TestServer, g: Grief) {
    s.game.game_op(GameOp::Grief(g));
}

fn center(p: [i32; 3]) -> [f64; 3] {
    [
        f64::from(p[0]) + 0.5,
        f64::from(p[1]),
        f64::from(p[2]) + 0.5,
    ]
}

#[test]
fn a_bee_grows_a_crop_that_did_not_change() {
    let (mut s, _, sp) = world("grief-tend");
    let at = [sp[0] + 3, sp[1], sp[2]];
    let [young, older, ripe] = ["0", "1", "7"].map(|age| with("wheat", &[("age", age)]));
    put(&mut s, [at[0], at[1] - 1, at[2]], state("farmland"));
    put(&mut s, at, young);
    let tend = Grief::Tend {
        pos: at,
        from: young,
        to: older,
    };
    grief(&mut s, tend);
    assert_eq!(s.game.bs(at), older);
    put(&mut s, at, ripe);
    grief(&mut s, tend);
    assert_eq!(s.game.bs(at), ripe);
}

#[test]
fn an_enderman_picks_up_a_block_next_to_it() {
    let (mut s, _, sp) = world("grief-take");
    let c = [sp[0] + 12, sp[1], sp[2]];
    let dirt = state("dirt");
    let stone = state("stone");
    // A dirt pocket two high under a stone roof.
    for x in -2..=2 {
        for z in -2..=2 {
            for y in 0..2 {
                if (x, z) != (0, 0) {
                    put(&mut s, [c[0] + x, c[1] + y, c[2] + z], dirt);
                }
            }
            put(&mut s, [c[0] + x, c[1] + 3, c[2] + z], stone);
        }
    }
    let man = s
        .game
        .summon("minecraft:enderman", center(c))
        .expect("enderman");
    let mut took = None;
    for t in 0..4000 {
        s.tick();
        s.drain();
        let held = s.game.entities.get(man).map_or(0, carried_block);
        if held != 0 {
            took = Some((t, held));
            break;
        }
    }
    let (_, held) = took.expect("the enderman took a block");
    assert_eq!(held, dirt);
    let mut gone = Vec::new();
    for x in -2..=2 {
        for z in -2..=2 {
            for y in 0..2 {
                let p = [c[0] + x, c[1] + y, c[2] + z];
                if (x, z) != (0, 0) && s.game.bs(p) != dirt {
                    gone.push(p);
                }
            }
        }
    }
    assert_eq!(gone.len(), 1, "one block went, {gone:?}");
    let g = gone[0];
    assert!(
        (g[0] - c[0]).abs() <= 1 && (g[2] - c[2]).abs() <= 1,
        "within reach"
    );
}

#[test]
fn an_enderman_puts_its_block_where_it_may_stay() {
    let (mut s, _, sp) = world("grief-place");
    let c = [sp[0] + 10, sp[1], sp[2]];
    let man = s
        .game
        .summon("minecraft:enderman", center(c))
        .expect("enderman");
    let grass = state("grass_block");
    if let Some(e) = s.game.entities.get_mut(man) {
        set_carried_block(e, grass);
    }
    // No ground under a spot in the air.
    let high = [c[0] + 1, c[1] + 1, c[2]];
    grief(
        &mut s,
        Grief::Place {
            enderman: man,
            pos: high,
        },
    );
    assert_eq!(s.game.bs(high), 0);
    // Another mob in the way keeps the block in hand.
    let busy = [c[0], c[1], c[2] + 1];
    let pig = s.game.summon("minecraft:pig", center(busy)).expect("pig");
    grief(
        &mut s,
        Grief::Place {
            enderman: man,
            pos: busy,
        },
    );
    assert_eq!(s.game.bs(busy), 0, "the pig stands there");
    assert_eq!(s.game.entities.get(man).map_or(0, carried_block), grass);
    if let Some(e) = s.game.entities.get_mut(pig) {
        e.removed = true;
    }
    // Next to it on solid ground the block goes down.
    let spot = [c[0] + 1, c[1], c[2]];
    grief(
        &mut s,
        Grief::Place {
            enderman: man,
            pos: spot,
        },
    );
    let placed = s.game.bs(spot);
    assert!(magnetite_block::state::is(placed, "minecraft:grass_block"));
    assert_eq!(s.game.entities.get(man).map_or(1, carried_block), 0);
}

#[test]
fn a_cancelled_change_block_event_leaves_the_block() {
    let (mut s, _, sp) = world("grief-cancel");
    let c = [sp[0] + 10, sp[1], sp[2]];
    let man = s
        .game
        .summon("minecraft:enderman", center(c))
        .expect("enderman");
    let melon = state("melon");
    let spot = [c[0] + 1, c[1], c[2]];
    put(&mut s, spot, melon);
    fake::listen();
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    grief(
        &mut s,
        Grief::Take {
            enderman: man,
            pos: spot,
            state: melon,
        },
    );
    fake::clear_answers();
    assert_eq!(s.game.bs(spot), melon, "the melon stays");
    assert_eq!(s.game.entities.get(man).map_or(1, carried_block), 0);
    let fired: Vec<_> = fake::fired()
        .into_iter()
        .filter(|(k, _)| *k == ids::ENTITY_CHANGE_BLOCK)
        .collect();
    assert_eq!(fired.len(), 1);
    let mut r = fake::read(&fired[0].1);
    assert_eq!(r.int(), Some(man));
    assert_eq!(r.str().as_deref(), Some("minecraft:enderman"));
    r.double();
    r.double();
    r.double();
    assert_eq!(
        (r.int(), r.int(), r.int()),
        (Some(spot[0]), Some(spot[1]), Some(spot[2]))
    );
    assert_eq!(r.int(), Some(0), "the melon would turn to air");
    // The melon goes into the hands of the enderman.
    grief(
        &mut s,
        Grief::Take {
            enderman: man,
            pos: spot,
            state: melon,
        },
    );
    assert_eq!(s.game.bs(spot), 0);
    assert_eq!(s.game.entities.get(man).map_or(0, carried_block), melon);
}

#[test]
fn a_dead_enderman_drops_its_block_as_with_silk_touch() {
    let (mut s, _, sp) = world("grief-drop");
    // Calm endermen keep what they hold until they die.
    s.game
        .world
        .cmd
        .rules
        .set(rule::MOB_GRIEFING, Value::Bool(false));
    let carrier = |s: &mut TestServer, dx: i32, block: &str| {
        let at = center([sp[0] + dx, sp[1], sp[2] + 3]);
        let man = s.game.summon("minecraft:enderman", at).expect("enderman");
        if let Some(e) = s.game.entities.get_mut(man) {
            set_carried_block(e, state(block));
        }
        // A tick lets the enderman see the rules it dies under.
        s.tick();
        s.drain();
        man
    };
    let kill = |s: &mut TestServer, man: i32| {
        s.game
            .hurt_entity(man, DamageSource::named("minecraft:generic"), 1000.0);
        for _ in 0..2 {
            s.tick();
            s.drain();
        }
    };
    let man = carrier(&mut s, 4, "grass_block");
    kill(&mut s, man);
    assert_eq!(
        items(&mut s, "grass_block"),
        1,
        "silk touch keeps the grass"
    );
    assert_eq!(items(&mut s, "dirt"), 0);
    s.game
        .world
        .cmd
        .rules
        .set(rule::MOB_DROPS, Value::Bool(false));
    let man = carrier(&mut s, 8, "melon");
    kill(&mut s, man);
    assert_eq!(items(&mut s, "melon"), 0, "no mob drops, no melon");
}

// Stone on every side of a block.
fn pocket(s: &mut TestServer, c: [i32; 3], block: u32) {
    for d in [
        [1, 0, 0],
        [-1, 0, 0],
        [0, 1, 0],
        [0, -1, 0],
        [0, 0, 1],
        [0, 0, -1],
    ] {
        put(s, [c[0] + d[0], c[1] + d[1], c[2] + d[2]], block);
    }
}

#[test]
fn a_silverfish_hides_in_stone() {
    let (mut s, _, sp) = world("grief-merge");
    let c = [sp[0] + 12, sp[1], sp[2]];
    let stone = state("stone");
    pocket(&mut s, c, stone);
    let fish = s
        .game
        .summon("minecraft:silverfish", center(c))
        .expect("silverfish");
    let mut hid = false;
    for _ in 0..600 {
        s.tick();
        s.drain();
        if s.game.entities.get(fish).is_none_or(|e| e.removed) {
            hid = true;
            break;
        }
    }
    assert!(hid, "the silverfish went into the stone");
    let infested = state("infested_stone");
    let turned = [
        [1, 0, 0],
        [-1, 0, 0],
        [0, 1, 0],
        [0, -1, 0],
        [0, 0, 1],
        [0, 0, -1],
    ]
    .iter()
    .filter(|d| s.game.bs([c[0] + d[0], c[1] + d[1], c[2] + d[2]]) == infested)
    .count();
    assert_eq!(turned, 1, "one stone is infested now");
}

#[test]
fn a_hurt_silverfish_breaks_its_friends_out() {
    let (mut s, player, sp) = world("grief-wake");
    let c = [sp[0] + 6, sp[1], sp[2]];
    let infested = state("infested_stone");
    let spots = [
        [c[0] + 3, c[1], c[2]],
        [c[0] - 3, c[1], c[2] + 2],
        [c[0], c[1] + 1, c[2] - 4],
    ];
    for p in spots {
        put(&mut s, p, infested);
    }
    let fish = s
        .game
        .summon("minecraft:silverfish", center(c))
        .expect("silverfish");
    let before = count(&mut s, "minecraft:silverfish");
    let from = s.game.entities.get(player).expect("player").pos;
    let hit = DamageSource::named("minecraft:player_attack").caused_by(player, from, true);
    s.game.hurt_entity(fish, hit, 0.5);
    let mut broke = 0;
    for _ in 0..80 {
        s.tick();
        s.drain();
        broke = spots.iter().filter(|&&p| s.game.bs(p) != infested).count();
        if broke > 0 {
            break;
        }
    }
    assert!(broke > 0, "a friend broke out");
    for p in spots {
        let b = s.game.bs(p);
        assert!(
            b == infested || b == 0,
            "broken blocks leave air, not stone"
        );
    }
    assert!(
        count(&mut s, "minecraft:silverfish") >= before + broke,
        "each broken block let a silverfish out"
    );

    // Without mob griefing they turn back into plain stone and nothing comes out.
    let (mut s, player, sp) = world("grief-wake-calm");
    s.game
        .world
        .cmd
        .rules
        .set(rule::MOB_GRIEFING, Value::Bool(false));
    let c = [sp[0] + 6, sp[1], sp[2]];
    let spot = [c[0] + 2, c[1], c[2]];
    put(&mut s, spot, infested);
    let fish = s
        .game
        .summon("minecraft:silverfish", center(c))
        .expect("silverfish");
    let from = s.game.entities.get(player).expect("player").pos;
    let magic = DamageSource::named("minecraft:magic").caused_by(player, from, true);
    s.game.hurt_entity(fish, magic, 0.5);
    for _ in 0..80 {
        s.tick();
        s.drain();
        if s.game.bs(spot) != infested {
            break;
        }
    }
    assert_eq!(s.game.bs(spot), state("stone"), "back to its host");
    assert_eq!(count(&mut s, "minecraft:silverfish"), 1);
}

#[test]
fn breaking_an_infested_block_lets_a_silverfish_out() {
    let (mut s, _, sp) = world("grief-infested");
    let p = [sp[0] + 5, sp[1], sp[2]];
    let deep = with("infested_deepslate", &[("axis", "x")]);
    put(&mut s, p, deep);
    s.game.with_level(|l| {
        magnetite_block::destroy_block(l, p, true, magnetite_block::flags::LIMIT);
    });
    assert_eq!(s.game.bs(p), 0);
    assert_eq!(count(&mut s, "minecraft:silverfish"), 1, "one came out");
    // A plain host block holds nobody.
    let q = [sp[0] + 5, sp[1], sp[2] + 2];
    put(&mut s, q, state("deepslate"));
    s.game.with_level(|l| {
        magnetite_block::destroy_block(l, q, true, magnetite_block::flags::LIMIT);
    });
    assert_eq!(count(&mut s, "minecraft:silverfish"), 1);
    s.game
        .world
        .cmd
        .rules
        .set(rule::BLOCK_DROPS, Value::Bool(false));
    put(&mut s, q, state("infested_cobblestone"));
    s.game.with_level(|l| {
        magnetite_block::destroy_block(l, q, true, magnetite_block::flags::LIMIT);
    });
    assert_eq!(
        count(&mut s, "minecraft:silverfish"),
        1,
        "no drops, no silverfish"
    );
    // A silk touch tool keeps it in.
    s.game
        .world
        .cmd
        .rules
        .set(rule::BLOCK_DROPS, Value::Bool(true));
    let mut tool = magnetite_nbt::Compound::new();
    tool.insert(
        "id".into(),
        magnetite_nbt::Tag::String("minecraft:iron_pickaxe".into()),
    );
    tool.insert("count".into(), magnetite_nbt::Tag::Int(1));
    let mut ench = magnetite_nbt::Compound::new();
    ench.insert("minecraft:silk_touch".into(), magnetite_nbt::Tag::Int(1));
    let mut comps = magnetite_nbt::Compound::new();
    comps.insert(
        "minecraft:enchantments".into(),
        magnetite_nbt::Tag::Compound(ench),
    );
    tool.insert("components".into(), magnetite_nbt::Tag::Compound(comps));
    let silky = magnetite_entity::item_from_nbt(&tool).expect("tool");
    let stone = state("infested_stone");
    s.game.with_level(|l| {
        magnetite_block::blocks::spawn_after_break(l, stone, q, &silky);
    });
    assert_eq!(count(&mut s, "minecraft:silverfish"), 1, "silk touch");
    s.game.with_level(|l| {
        let plain = ItemStack::empty();
        magnetite_block::blocks::spawn_after_break(l, stone, q, &plain);
    });
    assert_eq!(count(&mut s, "minecraft:silverfish"), 2, "bare hands");
}

#[test]
fn an_explosion_lets_the_silverfish_out() {
    let (mut s, _, sp) = world("grief-blast");
    let p = [sp[0] + 8, sp[1], sp[2]];
    put(&mut s, p, state("infested_stone_bricks"));
    s.game.explode(magnetite_entity::Explosion {
        pos: magnetite_entity::Vec3::new(
            f64::from(p[0]) + 0.5,
            f64::from(p[1]) + 1.5,
            f64::from(p[2]) + 0.5,
        ),
        power: 3.0,
        fire: false,
        breaks_blocks: true,
        source: None,
        direct: None,
        by_player: false,
        damage_kind: DamageSource::named("minecraft:explosion").kind,
        interaction: magnetite_entity::ExplosionInteraction::Block,
        block: None,
    });
    assert_eq!(s.game.bs(p), 0, "the blast took the block");
    assert!(
        count(&mut s, "minecraft:silverfish") >= 1,
        "and the silverfish came out"
    );
}

#[test]
fn a_rabbit_eats_the_carrots_it_stands_in() {
    let (mut s, _, sp) = world("grief-rabbit");
    let c = [sp[0] + 8, sp[1], sp[2]];
    put(
        &mut s,
        [c[0], c[1] - 1, c[2]],
        with("farmland", &[("moisture", "7")]),
    );
    let ripe = with("carrots", &[("age", "7")]);
    put(&mut s, c, ripe);
    let at = [
        f64::from(c[0]) + 0.5,
        f64::from(c[1]) - 0.0625,
        f64::from(c[2]) + 0.5,
    ];
    s.game.summon("minecraft:rabbit", at).expect("rabbit");
    let mut ate = false;
    for _ in 0..200 {
        s.tick();
        s.drain();
        if s.game.bs(c) != ripe {
            ate = true;
            break;
        }
    }
    assert!(ate, "the rabbit took a bite");
    assert_eq!(s.game.bs(c), with("carrots", &[("age", "6")]));
}

#[test]
fn a_fox_picks_sweet_berries() {
    let (mut s, _, sp) = world("grief-fox");
    let c = [sp[0] + 10, sp[1], sp[2]];
    let bush = [c[0] + 1, c[1], c[2]];
    let ripe = with("sweet_berry_bush", &[("age", "3")]);
    put(&mut s, bush, ripe);
    // Walls keep the fox next to the bush.
    let stone = state("stone");
    for d in [[-1, 0], [0, 1], [0, -1], [1, 1], [1, -1], [2, 0]] {
        for y in 0..2 {
            put(&mut s, [c[0] + d[0], c[1] + y, c[2] + d[1]], stone);
        }
    }
    let fox = s.game.summon("minecraft:fox", center(c)).expect("fox");
    // Some foxes spawn with an item in their mouth.
    let e = s.game.entities.get_mut(fox).expect("fox");
    e.set_equipment(0, ItemStack::empty());
    let mut picked = false;
    for _ in 0..3000 {
        s.tick();
        s.drain();
        if s.game.bs(bush) != ripe {
            picked = true;
            break;
        }
    }
    assert!(picked, "the fox picked the bush");
    assert_eq!(s.game.bs(bush), with("sweet_berry_bush", &[("age", "1")]));
    let berries = magnetite_data::registries::ITEM
        .id("sweet_berries")
        .expect("item") as i32;
    let held = s.game.entities.get(fox).map(|e| e.equipment(0));
    assert_eq!(
        held.map(|h| h.item),
        Some(berries),
        "one berry in its mouth"
    );
}

#[test]
fn a_fox_takes_glow_berries_and_plugins_may_stop_it() {
    let (mut s, _, sp) = world("grief-vines");
    let c = [sp[0] + 10, sp[1], sp[2]];
    let fox = s.game.summon("minecraft:fox", center(c)).expect("fox");
    let vine = [c[0] + 1, c[1] + 2, c[2]];
    put(&mut s, [vine[0], vine[1] + 1, vine[2]], state("stone"));
    let full = with("cave_vines", &[("berries", "true")]);
    put(&mut s, vine, full);
    fake::listen();
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    grief(&mut s, Grief::Berries { fox, pos: vine });
    fake::clear_answers();
    assert_eq!(s.game.bs(vine), full, "the plugin kept the berries");
    grief(&mut s, Grief::Berries { fox, pos: vine });
    assert!(!magnetite_block::state::flag(s.game.bs(vine), "berries"));
    assert_eq!(items(&mut s, "glow_berries"), 1);
    // A bush asks with its picked state and keeps its age when refused.
    let bush = [c[0] - 1, c[1], c[2]];
    let ripe = with("sweet_berry_bush", &[("age", "3")]);
    put(&mut s, bush, ripe);
    let _ = fake::fired();
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    grief(&mut s, Grief::Berries { fox, pos: bush });
    fake::clear_answers();
    assert_eq!(s.game.bs(bush), ripe);
    assert_eq!(items(&mut s, "sweet_berries"), 0, "nothing dropped");
    let fired: Vec<_> = fake::fired()
        .into_iter()
        .filter(|(k, _)| *k == ids::ENTITY_CHANGE_BLOCK)
        .collect();
    assert_eq!(fired.len(), 1);
    let mut r = fake::read(&fired[0].1);
    assert_eq!(r.int(), Some(fox));
    assert_eq!(r.str().as_deref(), Some("minecraft:fox"));
    r.double();
    r.double();
    r.double();
    assert_eq!(
        (r.int(), r.int(), r.int()),
        (Some(bush[0]), Some(bush[1]), Some(bush[2]))
    );
    let picked = with("sweet_berry_bush", &[("age", "1")]);
    assert_eq!(r.int(), Some(picked as i32), "the bush would be picked");
}

#[test]
fn an_end_crystal_lights_the_air_it_stands_in() {
    let (mut s, _, sp) = world("grief-crystal");
    let p = [sp[0] + 3, sp[1], sp[2] + 3];
    let crystal = s
        .game
        .summon("minecraft:end_crystal", center(p))
        .expect("crystal");
    fake::listen();
    fake::answer(ids::BLOCK_IGNITE, vec![CANCELLED]);
    grief(&mut s, Grief::Kindle { crystal, pos: p });
    fake::clear_answers();
    assert_eq!(s.game.bs(p), 0, "the plugin kept the fire out");
    let fired: Vec<_> = fake::fired()
        .into_iter()
        .filter(|(k, _)| *k == ids::BLOCK_IGNITE)
        .collect();
    assert_eq!(fired.len(), 1);
    let mut r = fake::read(&fired[0].1);
    assert_eq!(
        (r.int(), r.int(), r.int()),
        (Some(p[0]), Some(p[1]), Some(p[2]))
    );
    assert_eq!(r.int(), Some(magnetite_block::plugin::cause::ENDER_CRYSTAL));
    assert_eq!(r.int(), Some(0), "no source block");
    assert_eq!(r.int(), Some(crystal), "the crystal lit it");
    grief(&mut s, Grief::Kindle { crystal, pos: p });
    assert!(magnetite_block::state::is(s.game.bs(p), "minecraft:fire"));
}

#[test]
fn a_zombie_breaks_a_whole_door() {
    let (mut s, _, sp) = world("grief-door");
    let low = [sp[0] + 4, sp[1], sp[2] + 4];
    let high = [low[0], low[1] + 1, low[2]];
    let half = |h| with("oak_door", &[("half", h)]);
    put(&mut s, low, half("lower"));
    put(&mut s, high, half("upper"));
    let zombie = s
        .game
        .summon("minecraft:zombie", center([low[0] + 1, low[1], low[2]]))
        .expect("zombie");
    let breaks = |from| Grief::BreakDoor {
        mob: zombie,
        pos: high,
        from,
    };
    // A door that changed since is left alone.
    grief(&mut s, breaks(half("lower")));
    assert_eq!(s.game.bs(high), half("upper"));
    fake::listen();
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    grief(&mut s, breaks(half("upper")));
    let fired: Vec<_> = fake::fired()
        .into_iter()
        .filter(|(k, _)| *k == ids::ENTITY_CHANGE_BLOCK)
        .collect();
    fake::clear_answers();
    assert_eq!(fired.len(), 1, "one event for one door");
    let mut r = fake::read(&fired[0].1);
    assert_eq!(r.int(), Some(zombie));
    assert_eq!(r.str().as_deref(), Some("minecraft:zombie"));
    let _at = [r.double(), r.double(), r.double()];
    assert_eq!([r.int(), r.int(), r.int()], high.map(Some));
    // The door turns to air.
    assert_eq!((r.int(), r.int(), r.int()), (Some(0), Some(0), Some(1)));
    assert_eq!(s.game.bs(high), half("upper"));
    grief(&mut s, breaks(half("upper")));
    assert_eq!((s.game.bs(low), s.game.bs(high)), (0, 0));
    assert_eq!(items(&mut s, "oak_door"), 1, "the lower half drops it");
}

#[test]
fn a_blast_rolls_the_tables_with_its_entity_and_decays_the_drops() {
    let (mut s, _, sp) = world("grief-blast-loot");
    let tnt = s.game.summon("minecraft:tnt", center(sp)).expect("tnt");
    let spots: Vec<[i32; 3]> = (0..60)
        .map(|i| [sp[0] + i % 10, sp[1], sp[2] + i / 10])
        .collect();
    let mut blast = |block: u32, item: &str, source, keep| {
        for &p in &spots {
            put(&mut s, p, block);
        }
        let ex = magnetite_entity::Explosion {
            pos: magnetite_entity::Vec3::from_array(center(sp)),
            power: 4.0,
            fire: false,
            breaks_blocks: true,
            source,
            direct: None,
            by_player: false,
            damage_kind: DamageSource::kind_of("minecraft:explosion"),
            interaction: magnetite_entity::ExplosionInteraction::Tnt,
            block: None,
        };
        s.game.blow_blocks(&ex, &spots, keep, false);
        let dropped = items(&mut s, item);
        let ents = &mut s.game.entities;
        for id in ents.ids() {
            if let Some(e) = ents.get_mut(id)
                && e.item().is_some()
            {
                e.removed = true;
            }
        }
        dropped
    };
    let snow = with("snow", &[("layers", "2")]);
    assert_eq!(blast(snow, "snowball", None, 1.0), 0, "nobody broke it");
    assert_eq!(blast(snow, "snowball", Some(tnt), 1.0), 120);
    // Dirt drops whatever broke it.
    let dirt = state("dirt");
    assert_eq!(blast(dirt, "dirt", None, 1.0), 60);
    let kept = blast(dirt, "dirt", None, 0.25);
    assert!((1..40).contains(&kept), "{kept} of 60");
}

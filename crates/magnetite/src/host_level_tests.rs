// Host operations of the general World, Block and Chunk API.

use crate::game::test_server::TestServer;
use crate::world_access;
use magnetite_block::{Dir, Level};
use magnetite_entity::Vec3;
use magnetite_jvm::Host as _;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::Tag;
use magnetite_world::ChunkPos;

fn spawner_call(
    s: &TestServer,
    build: impl FnOnce(&mut WireWriter),
) -> Result<(Vec<u8>, bool), i32> {
    let mut input = WireWriter::new();
    build(&mut input);
    let input = input.finish();
    let mut out = WireWriter::new();
    let queued = crate::spawning::mob_spawner::host_op(
        &s.game.host,
        0,
        &mut WireReader::new(&input),
        &mut out,
    )?;
    Ok((out.finish(), queued.is_some()))
}

fn feet(s: &mut TestServer, id: i32) -> [i32; 3] {
    let p = s.game.entities.get(id).expect("player").pos;
    [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32]
}

#[test]
fn spawner_op_checks_players_restarts_timers_and_saves_items() {
    let mut s = TestServer::new("host-spawner-op");
    s.join(0, 1, false);
    for _ in 0..5 {
        s.tick();
    }
    let id = *s.game.views.keys().next().expect("p0 joined");
    let at = feet(&mut s, id);
    let active = |s: &TestServer, pos: [i32; 3], range: i32| {
        let (out, queued) = spawner_call(s, |w| {
            w.int(0).int(pos[0]).int(pos[1]).int(pos[2]).int(range);
        })
        .expect("activation check");
        assert!(!queued);
        WireReader::new(&out).int() == Some(1)
    };
    // The distance to the spawner centre is below the range.
    assert!(active(&s, [at[0] + 3, at[1], at[2]], 16));
    assert!(!active(&s, [at[0] + 40, at[1], at[2]], 16));
    assert!(
        active(&s, [at[0] + 400, at[1], at[2]], -1),
        "a negative range is any distance"
    );
    // Spectators never wake a spawner.
    s.game.console.push("gamemode spectator p0".into());
    for _ in 0..3 {
        s.tick();
    }
    assert!(!active(&s, [at[0] + 3, at[1], at[2]], 16));

    // A reset rolls a delay between the bounds and asks clients to restart theirs.
    let mut data = magnetite_nbt::Compound::new();
    data.insert("MinSpawnDelay".into(), Tag::Short(100));
    data.insert("MaxSpawnDelay".into(), Tag::Short(120));
    data.insert("Delay".into(), Tag::Short(5));
    let mut bytes = Vec::new();
    magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(data)));
    for _ in 0..8 {
        let (out, queued) = spawner_call(&s, |w| {
            w.int(1).int(2).int(at[1]).int(14).bytes(&bytes);
        })
        .expect("reset");
        assert!(queued, "the block event waits for the main window");
        let mut r = WireReader::new(&out);
        let mut nbt = r.bytes().expect("data");
        let Ok(Some(Tag::Compound(back))) = magnetite_nbt::read_network(&mut nbt) else {
            panic!("reset data");
        };
        let delay = back.get("Delay").and_then(Tag::as_i64).expect("delay");
        assert!((100..120).contains(&delay), "delay {delay}");
        assert_eq!(back.get("MinSpawnDelay").and_then(Tag::as_i64), Some(100));
    }

    // An item is saved like an item entity holds it.
    let encode = |stack: &magnetite_protocol::types::ItemStack| {
        use magnetite_protocol::Encode;
        let mut bytes = Vec::new();
        if !stack.is_empty() {
            stack.encode(&mut bytes);
        }
        bytes
    };
    let diamond = encode(&magnetite_inventory::stack::make("minecraft:diamond", 3));
    let (out, _) = spawner_call(&s, |w| {
        w.int(2).bytes(&diamond);
    })
    .expect("item");
    let mut r = WireReader::new(&out);
    let mut nbt = r.bytes().expect("tag");
    let Ok(Some(Tag::Compound(tag))) = magnetite_nbt::read_network(&mut nbt) else {
        panic!("item tag");
    };
    assert_eq!(
        tag.get("id").and_then(Tag::as_str),
        Some("minecraft:diamond")
    );
    assert_eq!(tag.get("count").and_then(Tag::as_i64), Some(3));
    let air = encode(&magnetite_protocol::types::ItemStack::empty());
    assert_eq!(
        spawner_call(&s, |w| {
            w.int(2).bytes(&air);
        })
        .err(),
        Some(-1)
    );
}

// One call of this module the way Java makes it. Bound runs it like the main window.
fn call(
    s: &mut TestServer,
    op: i32,
    bound: bool,
    build: impl FnOnce(&mut WireWriter),
) -> Result<Vec<u8>, i32> {
    let mut input = WireWriter::new();
    build(&mut input);
    let input = input.finish();
    let host = s.game.host.clone();
    crate::world_access::open(&s.game.chunks);
    crate::world_access::set_active(s.game.dims.active);
    let mut out = WireWriter::new();
    let mut ask = || host.level_call(op, 0, &mut WireReader::new(&input), &mut out);
    let r = if bound {
        crate::world_access::plugin_code(&s.game, ask)
    } else {
        ask()
    };
    crate::world_access::close();
    r.map(|_| out.finish())
}

fn state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).unwrap_or_else(|| panic!("{name}"))
}

fn set(s: &mut TestServer, at: [i32; 3], name: &str) {
    let st = state(name);
    s.game.ensure_chunk(crate::dimension::chunk_of(at));
    s.game
        .with_level(|l| magnetite_block::set_block(l, at, st, magnetite_block::flags::ALL));
}

fn block(s: &mut TestServer, at: [i32; 3]) -> u32 {
    s.game.with_level(|l| magnetite_block::Level::block(l, at))
}

// A world with one player standing at the returned feet position.
fn world(name: &str) -> (TestServer, i32, [i32; 3]) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    for _ in 0..5 {
        s.tick();
    }
    let id = *s.game.views.keys().next().expect("p0 joined");
    let at = feet(&mut s, id);
    (s, id, at)
}

fn int(b: &[u8]) -> i32 {
    WireReader::new(b).int().expect("int")
}

#[test]
fn block_facts_follow_the_vanilla_block_properties() {
    let mut s = TestServer::new("host-level-facts");
    let out = call(&mut s, super::op::BLOCK_FACTS, false, |_| {}).expect("facts");
    let mut r = WireReader::new(&out);
    let n = r.int().expect("count");
    let mut facts = std::collections::HashMap::new();
    for _ in 0..n {
        let name = r.str().expect("name").to_owned();
        let v: Vec<f32> = (0..5)
            .map(|_| f32::from_bits(r.int().expect("float") as u32))
            .collect();
        let flags = r.int().expect("flags");
        let push = r.int().expect("push");
        let instrument = r.str().expect("instrument").to_owned();
        assert!(r.str().is_some() && r.str().is_some_and(|t| t.starts_with("block.")));
        facts.insert(name, (v, flags, push, instrument));
    }
    assert_eq!(n as usize, magnetite_data::blocks::BLOCKS.len());
    let f = |n: &str| facts.get(n).unwrap_or_else(|| panic!("{n}")).clone();
    use super::fact::*;
    let stone = f("minecraft:stone");
    assert_eq!(stone.0[..2], [1.5, 6.0]);
    assert_eq!(stone.3, "basedrum");
    assert!(stone.1 & REQUIRES_TOOL != 0 && stone.1 & OCCLUDING != 0 && stone.1 & COLLISION != 0);
    assert!(stone.1 & (FLAMMABLE | BURNABLE | GRAVITY | INTERACTABLE) == 0);
    assert_eq!(f("minecraft:ice").0[2], 0.98);
    assert!(f("minecraft:sand").1 & GRAVITY != 0);
    assert!(f("minecraft:pointed_dripstone").1 & GRAVITY != 0);
    let planks = f("minecraft:oak_planks");
    assert!(planks.1 & FLAMMABLE != 0 && planks.1 & BURNABLE != 0);
    assert!(f("minecraft:chest").1 & INTERACTABLE != 0);
    assert!(
        f("minecraft:oak_wall_sign").1 & INTERACTABLE != 0,
        "a parent class counts"
    );
    assert!(f("minecraft:dirt").1 & INTERACTABLE == 0);
    assert!(f("minecraft:powder_snow").1 & COLLISION != 0);
    assert!(f("minecraft:short_grass").1 & COLLISION == 0);
    assert!(f("minecraft:glass").1 & OCCLUDING == 0);
    assert_eq!(f("minecraft:bedrock").0[0], -1.0);
    // Obsidian blocks, leaves break and glazed terracotta only pushes.
    assert_eq!(f("minecraft:obsidian").2, 3);
    assert_eq!(f("minecraft:oak_leaves").2, 2);
    assert_eq!(f("minecraft:white_glazed_terracotta").2, 1);
    assert_eq!(f("minecraft:stone").2, 0);
}

#[test]
fn block_queries_read_power_placement_tools_suffocation_and_climate() {
    let (mut s, id, at) = world("host-level-query");
    let p = [at[0] + 4, at[1] + 1, at[2] + 4];
    set(&mut s, p, "stone");
    set(&mut s, [p[0] + 1, p[1], p[2]], "redstone_block");
    let power = |s: &mut TestServer, face: i32| {
        let out = call(s, super::op::BLOCK_QUERY, true, |w| {
            w.int(super::query::POWER)
                .int(p[0])
                .int(p[1])
                .int(p[2])
                .int(face);
        })
        .expect("power");
        let mut r = WireReader::new(&out);
        [0; 5].map(|_| r.int().expect("int"))
    };
    // A redstone block powers the stone weakly.
    assert_eq!(power(&mut s, 6), [0, 1, 0, 1, 15]);
    // Which is none.
    assert_eq!(power(&mut s, 5), [0, 1, 0, 0, 0]);
    assert_eq!(power(&mut s, 4), [0, 1, 0, 0, 0]);

    let can = |s: &mut TestServer, at: [i32; 3], name: &str| {
        let out = call(s, super::op::BLOCK_QUERY, false, |w| {
            w.int(super::query::CAN_PLACE)
                .int(at[0])
                .int(at[1])
                .int(at[2])
                .int(state(name) as i32);
        })
        .expect("can place");
        int(&out) == 1
    };
    assert!(can(&mut s, [p[0], p[1] + 1, p[2]], "torch"));
    assert!(!can(&mut s, [p[0], p[1] + 3, p[2]], "torch"));

    let tool = |s: &mut TestServer, name: &str, item: &str| {
        use magnetite_protocol::Encode;
        let mut bytes = Vec::new();
        if !item.is_empty() {
            magnetite_inventory::stack::make(item, 1).encode(&mut bytes);
        }
        let out = call(s, super::op::BLOCK_QUERY, false, |w| {
            w.int(super::query::TOOL)
                .int(state(name) as i32)
                .bytes(&bytes)
                .int(1);
        })
        .expect("tool");
        let mut r = WireReader::new(&out);
        let correct = r.int().expect("int") == 1;
        (correct, f32::from_bits(r.int().expect("float") as u32))
    };
    assert_eq!(
        tool(&mut s, "stone", "minecraft:wooden_pickaxe"),
        (true, 2.0)
    );
    assert_eq!(tool(&mut s, "stone", ""), (false, 1.0));
    assert_eq!(tool(&mut s, "dirt", ""), (true, 1.0));
    assert_eq!(
        tool(&mut s, "obsidian", "minecraft:stone_pickaxe"),
        (false, 4.0)
    );

    for (name, want) in [
        ("stone", true),
        ("glass", false),
        ("oak_leaves", false),
        ("soul_sand", true),
        ("air", false),
        ("piston", true),
    ] {
        let out = call(&mut s, super::op::BLOCK_QUERY, false, |w| {
            w.int(super::query::SUFFOCATING).int(state(name) as i32);
        })
        .expect("suffocating");
        assert_eq!(int(&out), i32::from(want), "{name}");
    }
    let extended = magnetite_block::state::with_flag(state("piston"), "extended", true);
    assert!(
        !super::suffocating(extended),
        "an extended piston lets entities through"
    );

    // The flat world is plains everywhere.
    let out = call(&mut s, super::op::BLOCK_QUERY, true, |w| {
        w.int(super::query::CLIMATE).int(p[0]).int(p[1]).int(p[2]);
    })
    .expect("climate");
    let mut r = WireReader::new(&out);
    let biome = r.int().expect("biome");
    assert_eq!(biome as u32, magnetite_world::biome_id("minecraft:plains"));
    assert_eq!(f64::from_bits(r.long().expect("t") as u64), 0.8f32 as f64);
    assert_eq!(f64::from_bits(r.long().expect("d") as u64), 0.4);
    // A biome and sea level in the query stand in for the stored biome.
    let desert = magnetite_world::biome_id("minecraft:desert") as i32;
    let given = |s: &mut TestServer, biome: i32| {
        call(s, super::op::BLOCK_QUERY, true, |w| {
            w.int(super::query::CLIMATE)
                .int(p[0])
                .int(p[1])
                .int(p[2])
                .int(biome)
                .int(63);
        })
    };
    let out = given(&mut s, desert).expect("given climate");
    let mut r = WireReader::new(&out);
    assert_eq!(r.int(), Some(desert));
    assert_eq!(f64::from_bits(r.long().expect("t") as u64), 2.0);
    assert_eq!(f64::from_bits(r.long().expect("d") as u64), 0.0);
    assert_eq!(given(&mut s, -1), Err(-1));

    // A player with an empty hand on the ground digs dirt at one over hardness times thirty.
    let dirt = [at[0], at[1] - 1, at[2]];
    let out = call(&mut s, super::op::BLOCK_QUERY, true, |w| {
        w.int(super::query::BREAK_SPEED)
            .int(dirt[0])
            .int(dirt[1])
            .int(dirt[2])
            .int(id);
    })
    .expect("break speed");
    let speed = f32::from_bits(int(&out) as u32);
    let hardness = magnetite_data::block_data::destroy_time(block(&mut s, dirt));
    assert!((speed - 1.0 / hardness / 30.0).abs() < 1e-6, "{speed}");
    // Without the main window the player cannot be read.
    let unbound = call(&mut s, super::op::BLOCK_QUERY, false, |w| {
        w.int(super::query::BREAK_SPEED)
            .int(dirt[0])
            .int(dirt[1])
            .int(dirt[2])
            .int(id);
    });
    assert_eq!(unbound.err(), Some(-2));
}

#[test]
fn block_actions_grow_and_tick_now_or_in_the_next_window() {
    let (mut s, _, at) = world("host-level-act");
    let soil = [at[0] + 3, at[1] - 1, at[2] + 3];
    set(&mut s, soil, "farmland");
    let crop = [soil[0], soil[1] + 1, soil[2]];
    set(&mut s, crop, "wheat");
    let age = |s: &mut TestServer| magnetite_block::state::int(block(s, crop), "age");
    assert_eq!(age(&mut s), 0);
    let meal = |s: &mut TestServer, at: [i32; 3], bound: bool| {
        let out = call(s, super::op::BLOCK_ACT, bound, |w| {
            w.int(super::act::BONE_MEAL)
                .int(at[0])
                .int(at[1])
                .int(at[2])
                .int(1);
        })
        .expect("bone meal");
        int(&out) == 1
    };
    assert!(meal(&mut s, crop, true));
    let grown = age(&mut s);
    assert!(grown > 0, "bone meal grew the wheat");
    // Stone takes no bone meal.
    let rock = [crop[0] + 2, crop[1], crop[2]];
    set(&mut s, rock, "stone");
    assert!(!meal(&mut s, rock, true));
    // Outside the main window it waits for the next one.
    assert!(meal(&mut s, crop, false));
    assert_eq!(age(&mut s), grown);
    s.game.apply_host_ops();
    assert!(age(&mut s) > grown || age(&mut s) == 7);

    // A scheduled tick drops sand hanging in the air.
    let sand = [at[0] + 5, at[1] + 6, at[2] + 5];
    set(&mut s, sand, "sand");
    call(&mut s, super::op::BLOCK_ACT, true, |w| {
        w.int(super::act::TICK)
            .int(sand[0])
            .int(sand[1])
            .int(sand[2])
            .int(1);
    })
    .expect("tick");
    assert!(
        magnetite_world::is_air(block(&mut s, sand)),
        "the sand fell"
    );
}

#[test]
fn plugins_tell_blocks_of_changes_and_schedule_ticks() {
    let (mut s, _, at) = world("host-level-updates");
    let fence = [at[0] + 6, at[1] + 1, at[2] + 6];
    let next = [fence[0] + 1, fence[1], fence[2]];
    set(&mut s, fence, "oak_fence");
    let update = |s: &mut TestServer, kind: i32, pos: [i32; 3], state: u32, args: [i32; 6]| {
        call(s, super::op::WORLD_ACT, true, |w| {
            w.int(kind).int(pos[0]).int(pos[1]).int(pos[2]);
            w.int(state as i32);
            for a in args {
                w.int(a);
            }
        })
        .expect("update");
    };
    let from = [next[0], next[1], next[2], Dir::East as i32, 2, 512];
    update(&mut s, super::world::SHAPE, fence, state("oak_fence"), from);
    let joined = block(&mut s, fence);
    assert_ne!(joined, state("oak_fence"), "the fence reaches east");

    // A torch without its block falls when it hears of the change.
    let torch = [at[0] + 9, at[1] + 5, at[2] + 9];
    let bulk = [torch[0], torch[1], torch[2], state("torch") as i32];
    s.game.host.set_blocks(0, &bulk, 0);
    s.game.apply_block_writes();
    assert_eq!(block(&mut s, torch), state("torch"));
    let one = [1, -1, 0, 0, 0, 0];
    let below = [torch[0], torch[1] - 1, torch[2]];
    update(
        &mut s,
        super::world::SHAPE,
        torch,
        0,
        [below[0], below[1], below[2], Dir::Down as i32, 2, 512],
    );
    update(&mut s, super::world::NEIGHBOR, torch, state("stone"), one);
    assert!(magnetite_world::is_air(block(&mut s, torch)));

    // The quiet form asks no listener.
    let torch = [at[0] + 12, at[1] + 5, at[2] + 9];
    let bulk = [torch[0], torch[1], torch[2], state("torch") as i32];
    s.game.host.set_blocks(0, &bulk, 0);
    s.game.apply_block_writes();
    let mut heard = |kind: i32| {
        use magnetite_entity::plugin_hooks::{fake, ids};
        fake::listen();
        let args = [kind, -1, 0, 0, 0, 0];
        update(&mut s, super::world::NEIGHBOR, torch, state("stone"), args);
        let events = fake::fired();
        events.iter().filter(|e| e.0 == ids::BLOCK_PHYSICS).count()
    };
    assert_eq!(heard(2), 0);
    assert_eq!(heard(1), 1);

    let sand = [at[0] + 9, at[1] + 5, at[2] + 6];
    let bulk = [sand[0], sand[1], sand[2], state("sand") as i32];
    s.game.host.set_blocks(0, &bulk, 0);
    s.game.apply_block_writes();
    update(
        &mut s,
        super::world::SCHEDULE,
        sand,
        state("sand"),
        [0, 1, 0, 0, 0, 0],
    );
    let waits = s.game.with_level(|l| {
        l.has_scheduled_tick(sand, magnetite_block::state::block_id(state("sand")))
    });
    assert!(waits, "the tick is scheduled");
    let asks = |s: &mut TestServer, pos: [i32; 3], name: &str, fluid: bool| {
        let out = call(s, super::op::BLOCK_QUERY, true, |w| {
            w.int(super::query::SCHEDULED);
            w.int(pos[0]).int(pos[1]).int(pos[2]);
            w.int(state(name) as i32).int(i32::from(fluid));
        })
        .expect("answer");
        WireReader::new(&out).int() == Some(1)
    };
    assert!(asks(&mut s, sand, "sand", false));
    assert!(!asks(&mut s, sand, "gravel", false), "another block");
    assert!(!asks(&mut s, sand, "sand", true), "no fluid");
    assert!(!asks(&mut s, sand, "water", true), "no fluid tick waits");
    let args = [1, 40, 0, 0, 0, 0];
    update(&mut s, super::world::SCHEDULE, sand, state("water"), args);
    assert!(asks(&mut s, sand, "water", true));
    let far = [sand[0] + 100_000, sand[1], sand[2]];
    assert!(!asks(&mut s, far, "sand", false), "no chunk loads for this");

    // A block event of a plugin runs like one of the block itself.
    use magnetite_protocol::packets::play::BlockEvent;
    use magnetite_protocol::{Decode, Packet};
    let note = [at[0] + 6, at[1] + 5, at[2] + 6];
    set(&mut s, note, "note_block");
    s.drain();
    update(
        &mut s,
        super::world::BLOCK_EVENT,
        note,
        state("note_block"),
        [0, 0, 0, 0, 0, 0],
    );
    let heard = s
        .packets(0)
        .iter()
        .filter_map(|b| {
            let mut r = b.as_slice();
            let pid = magnetite_protocol::read_varint(&mut r).ok()?;
            (pid == BlockEvent::ID)
                .then(|| BlockEvent::decode(&mut r).ok())
                .flatten()
        })
        .count();
    assert_eq!(heard, 1);
}

#[test]
fn lightning_explosions_and_level_events_reach_the_world() {
    use magnetite_protocol::packets::play::LevelEvent;
    use magnetite_protocol::{Decode, Packet};
    let (mut s, id, at) = world("host-level-world");
    let out = call(&mut s, super::op::WORLD_ACT, false, |w| {
        w.int(super::world::LIGHTNING);
        for c in [at[0] as f64 + 8.5, at[1] as f64, at[2] as f64 + 0.5] {
            w.double(c);
        }
        w.int(1);
    })
    .expect("lightning");
    let bolt = int(&out);
    s.game.apply_host_ops();
    let e = s
        .game
        .entities
        .get(bolt)
        .expect("the bolt joined the world");
    assert_eq!(e.kind.name, "minecraft:lightning_bolt");

    // Blocks around the centre break only with blocks on.
    let c = [at[0] + 10, at[1] + 1, at[2] + 10];
    for dx in -1..=1 {
        set(&mut s, [c[0] + dx, c[1], c[2]], "dirt");
    }
    let explode = |s: &mut TestServer, breaks: bool| {
        let out = call(s, super::op::WORLD_ACT, true, |w| {
            w.int(super::world::EXPLODE);
            for v in [c[0] as f64 + 0.5, c[1] as f64 + 0.5, c[2] as f64 + 0.5, 3.0] {
                w.double(v);
            }
            w.int(0).int(i32::from(breaks)).int(-1).int(1);
        })
        .expect("explode");
        int(&out) == 1
    };
    assert!(explode(&mut s, false));
    assert!(!magnetite_world::is_air(block(&mut s, c)));
    assert!(explode(&mut s, true));
    assert!(magnetite_world::is_air(block(&mut s, c)));

    s.drain();
    let event = |s: &mut TestServer,
                 kind: i32,
                 pos: [i32; 3],
                 data: i32,
                 radius: f64,
                 target: i32,
                 song: &str| {
        call(s, super::op::WORLD_ACT, false, |w| {
            w.int(super::world::LEVEL_EVENT)
                .int(kind)
                .int(pos[0])
                .int(pos[1])
                .int(pos[2])
                .int(data)
                .int(0);
            w.double(radius);
            w.int(target).str(song);
        })
        .expect("level event");
    };
    event(&mut s, 1505, at, 15, 64.0, -1, "");
    // A player out of range sees nothing.
    event(&mut s, 1500, [at[0] + 500, at[1], at[2]], 1, 16.0, -1, "");
    event(&mut s, 1010, at, 0, -1.0, id, "minecraft:cat");
    let events: Vec<(i32, i32)> = s
        .packets(0)
        .iter()
        .filter_map(|b| {
            let mut r = b.as_slice();
            let pid = magnetite_protocol::read_varint(&mut r).ok()?;
            (pid == LevelEvent::ID)
                .then(|| LevelEvent::decode(&mut r).ok())
                .flatten()
        })
        .map(|e| (e.kind, e.data))
        .collect();
    let cat = magnetite_data::network::registries()
        .iter()
        .find(|g| g.registry == "minecraft:jukebox_song")
        .and_then(|g| g.id_of("minecraft:cat"))
        .expect("cat song") as i32;
    assert!(events.contains(&(1505, 15)), "{events:?}");
    assert!(!events.iter().any(|e| e.0 == 1500), "{events:?}");
    assert!(events.contains(&(1010, cat)), "{events:?}");
}

#[test]
fn chunks_take_forced_flags_tickets_unloads_and_saved_fields() {
    use super::chunk::*;
    use magnetite_world::ChunkPos;
    let (mut s, _, at) = world("host-level-chunks");
    let chunk_call = |s: &mut TestServer,
                      bound: bool,
                      kind: i32,
                      c: [i32; 2],
                      rest: &dyn Fn(&mut WireWriter)| {
        call(s, super::op::CHUNK, bound, |w| {
            w.int(kind).int(c[0]).int(c[1]);
            rest(w);
        })
        .expect("chunk call")
    };
    let none = |_: &mut WireWriter| {};
    let yes = |w: &mut WireWriter| {
        w.int(1);
    };
    let no = |w: &mut WireWriter| {
        w.int(0);
    };
    let demo = |w: &mut WireWriter| {
        w.str("Demo");
    };
    let far = [(at[0] >> 4) + 40, (at[2] >> 4) + 40];
    assert_eq!(int(&chunk_call(&mut s, true, FORCED, far, &none)), 0);
    chunk_call(&mut s, true, SET_FORCED, far, &yes);
    assert_eq!(int(&chunk_call(&mut s, true, FORCED, far, &none)), 1);
    assert!(s.game.dims.cur.forced.contains(&far));
    assert!(
        s.game.world.cmd.forceloaded.contains(&far),
        "the forceload command sees it"
    );
    // The forced chunk loads with the next ticks.
    for _ in 0..5 {
        s.tick();
    }
    assert!(s.game.chunks.contains_key(&ChunkPos::new(far[0], far[1])));
    let list = chunk_call(&mut s, false, FORCED_LIST, [0, 0], &none);
    let mut r = WireReader::new(&list);
    assert_eq!(r.int(), Some(1));
    assert_eq!([r.int(), r.int()], [Some(far[0]), Some(far[1])]);
    // A forced chunk does not unload.
    assert_eq!(int(&chunk_call(&mut s, true, UNLOAD, far, &yes)), 0);
    chunk_call(&mut s, true, SET_FORCED, far, &no);
    assert_eq!(int(&chunk_call(&mut s, true, UNLOAD, far, &yes)), 1);
    assert!(!s.game.chunks.contains_key(&ChunkPos::new(far[0], far[1])));
    // The chunk of the player stays.
    let home = [at[0] >> 4, at[2] >> 4];
    assert_eq!(int(&chunk_call(&mut s, true, UNLOAD, home, &yes)), 0);

    // Plugin tickets load the chunk and two rings.
    let t = [far[0] + 10, far[1]];
    assert_eq!(int(&chunk_call(&mut s, false, TICKET_ADD, t, &demo)), 1);
    assert_eq!(
        int(&chunk_call(&mut s, false, TICKET_ADD, t, &demo)),
        0,
        "a plugin holds one ticket per chunk"
    );
    s.game.apply_host_ops();
    assert!(
        s.game
            .dims
            .cur
            .plugin_tickets
            .contains_key(&ChunkPos::new(t[0], t[1]))
    );
    for _ in 0..5 {
        s.tick();
    }
    assert!(s.game.chunks.contains_key(&ChunkPos::new(t[0] + 2, t[1])));
    assert!(
        s.game.sim_set.contains(&ChunkPos::new(t[0], t[1])),
        "the ticket chunk ticks"
    );
    assert_eq!(int(&chunk_call(&mut s, true, LOAD_LEVEL, t, &none)), 3);
    let list = chunk_call(&mut s, false, TICKET_LIST, [0, 0], &none);
    let mut r = WireReader::new(&list);
    assert_eq!(r.int(), Some(1));
    assert_eq!(
        (r.int(), r.int(), r.str()),
        (Some(t[0]), Some(t[1]), Some("Demo"))
    );
    assert_eq!(int(&chunk_call(&mut s, true, UNLOAD, t, &yes)), 0);
    chunk_call(&mut s, true, TICKETS_CLEAR, [0, 0], &demo);
    assert!(s.game.dims.cur.plugin_tickets.is_empty());
    assert_eq!(int(&chunk_call(&mut s, true, UNLOAD, t, &yes)), 1);

    // Inhabited time and plugin data land on the chunk and mark it for saving.
    chunk_call(&mut s, true, SET_INHABITED, home, &|w| {
        w.long(1234);
    });
    let time = chunk_call(&mut s, false, INHABITED, home, &none);
    assert_eq!(WireReader::new(&time).long(), Some(1234));
    let mut data = magnetite_nbt::Compound::new();
    data.insert("demo:mark".into(), Tag::from("hi"));
    let mut bytes = Vec::new();
    magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(data)));
    chunk_call(&mut s, false, SET_VALUES, home, &|w| {
        w.bytes(&bytes);
    });
    s.game.apply_host_ops();
    let back = chunk_call(&mut s, false, VALUES, home, &none);
    let mut b = WireReader::new(&back).bytes().expect("values");
    let Ok(Some(Tag::Compound(c))) = magnetite_nbt::read_network(&mut b) else {
        panic!("values");
    };
    assert_eq!(c.get("demo:mark"), Some(&Tag::from("hi")));
    let cell = s
        .game
        .chunks
        .get(&ChunkPos::new(home[0], home[1]))
        .expect("home");
    // Safe because no stage runs in the test.
    assert!(unsafe { cell.get() }.unsaved);
    // Loading without generation only finds saved chunks.
    let unknown = [far[0] + 400, far[1]];
    assert_eq!(int(&chunk_call(&mut s, true, LOAD, unknown, &no)), 0);
    assert_eq!(int(&chunk_call(&mut s, true, GENERATED, unknown, &none)), 0);
    assert_eq!(int(&chunk_call(&mut s, true, LOAD, unknown, &yes)), 1);
}

#[test]
fn biome_search_spirals_like_vanilla_and_spawn_settings_reach_spawning() {
    // The spiral starts at the centre and turns east then south.
    assert_eq!(
        super::spiral(1).collect::<Vec<_>>(),
        vec![
            [0, 0],
            [1, 0],
            [1, 1],
            [0, 1],
            [-1, 1],
            [-1, 0],
            [-1, -1],
            [0, -1],
            [1, -1]
        ]
    );
    assert!(super::spiral(0).eq([[0, 0]]));
    // Heights alternate up and down from the origin until both ends are passed.
    assert_eq!(super::out_from_origin(5, 0, 10, 3), vec![5, 8, 2]);
    assert_eq!(super::out_from_origin(1, 0, 10, 3), vec![1, 4, 7, 10]);
    let (mut s, _, at) = world("host-level-locate");
    let find = |s: &mut TestServer, biome: &str| {
        call(s, super::op::LOCATE, true, |w| {
            w.int(super::locate::BIOME)
                .int(at[0])
                .int(at[1])
                .int(at[2])
                .int(64)
                .int(32)
                .int(64)
                .int(1)
                .str(biome);
        })
        .expect("locate")
    };
    let found = find(&mut s, "minecraft:plains");
    let mut r = WireReader::new(&found);
    assert_eq!(r.int(), Some(1));
    assert_eq!(
        [r.int(), r.int(), r.int()],
        [Some(at[0]), Some(at[1]), Some(at[2])]
    );
    assert_eq!(r.str(), Some("minecraft:plains"));
    assert_eq!(int(&find(&mut s, "minecraft:desert")), 0);

    // Spawn limits and ticks read back and reach the spawn state of the world.
    let set = |s: &mut TestServer, field: i32, cat: i32, v: i64| {
        call(s, super::op::WORLD_SETTINGS, false, |w| {
            w.int(super::settings::SET_SPAWN)
                .int(field)
                .int(cat)
                .long(v);
        })
        .expect("set spawn");
    };
    set(&mut s, 0, 0, 0);
    set(&mut s, 1, 1, 20);
    set(&mut s, 2, 0, 2);
    let got = call(&mut s, super::op::WORLD_SETTINGS, false, |w| {
        w.int(super::settings::SPAWN);
    })
    .expect("spawn");
    let mut r = WireReader::new(&got);
    let rows: Vec<(i32, i32, i64)> = (0..7)
        .map(|_| (r.int().unwrap(), r.int().unwrap(), r.long().unwrap()))
        .collect();
    assert_eq!(rows[0], (0, 70, 1));
    assert_eq!(rows[1], (-1, 10, 20));
    assert_eq!(r.int(), Some(2));
    s.game.apply_spawn_settings();
    assert_eq!(s.game.mob_spawn.plugin.limit(0), Some(0));
    assert_eq!(s.game.mob_spawn.plugin.ticks(1), 20);
    assert!(!s.game.mob_spawn.plugin.allows(true) && s.game.mob_spawn.plugin.allows(false));
    assert_eq!(s.game.mob_spawn.limit(0), 0, "a zero limit stops monsters");
}

#[test]
fn lightning_finds_rods_topping_their_column_and_points_of_interest() {
    let (mut s, _, at) = world("host-level-rods");
    let rod = [at[0] + 6, at[1], at[2] + 6];
    set(&mut s, rod, "lightning_rod");
    let spot = |s: &mut TestServer, kind: i32, p: [i32; 3]| {
        let out = call(s, super::op::WORLD_ACT, true, |w| {
            w.int(kind).int(p[0]).int(p[1]).int(p[2]);
        })
        .expect("spot");
        let mut r = WireReader::new(&out);
        (r.int() == Some(1)).then(|| [r.int().unwrap(), r.int().unwrap(), r.int().unwrap()])
    };
    assert_eq!(
        spot(&mut s, super::world::LIGHTNING_ROD, at),
        Some([rod[0], rod[1] + 1, rod[2]])
    );
    // A storm near the rod strikes it.
    assert_eq!(
        spot(
            &mut s,
            super::world::LIGHTNING_TARGET,
            [at[0] + 2, at[1], at[2] + 2]
        ),
        Some([rod[0], rod[1] + 1, rod[2]])
    );
    let far = [at[0] + 400, at[1] + 30, at[2]];
    assert_eq!(spot(&mut s, super::world::LIGHTNING_TARGET, far), None);
    // A rod with a block over it no longer tops its column.
    set(&mut s, [rod[0], rod[1] + 3, rod[2]], "stone");
    assert_eq!(spot(&mut s, super::world::LIGHTNING_ROD, at), None);

    let out = call(&mut s, super::op::LOCATE, true, |w| {
        w.int(super::locate::POI)
            .int(at[0])
            .int(at[1])
            .int(at[2])
            .int(32)
            .int(0)
            .int(1)
            .int(1)
            .str("minecraft:lightning_rod");
    })
    .expect("poi");
    let mut r = WireReader::new(&out);
    assert_eq!(r.int(), Some(1));
    assert_eq!([r.int(), r.int(), r.int()], rod.map(Some));
    assert_eq!(r.str(), Some("minecraft:lightning_rod"));
}

#[test]
fn forceload_works_on_the_dimension_of_its_source() {
    let mut s = TestServer::new("forceload-dims");
    let mut run = |line: &str| s.game.run_console_capture(line);
    let (n, out) = run("forceload add 160 0 191 15");
    assert_eq!(n, 2, "{out}");
    assert_eq!(
        out.trim(),
        "Marked 2 chunks in minecraft:overworld from [10, 0] to [11, 0] to be force loaded"
    );
    let nether = "execute in minecraft:the_nether run forceload";
    let (n, out) = run(&format!("{nether} query"));
    assert_eq!(n, 0);
    assert!(out.contains("No force loaded chunks were found in minecraft:the_nether"));
    assert_eq!(run(&format!("{nether} add 160 0 175 15")).0, 1);
    assert_eq!(run(&format!("{nether} query 160 0")).0, 1);
    let (n, out) = run(&format!("{nether} query 180 0"));
    assert_eq!(n, 0, "only the overworld forces that chunk");
    assert!(out.contains("Chunk at [11, 0] in minecraft:the_nether is not marked"));
    // Only the chunk that changes is named.
    let (n, out) = run(&format!("{nether} add 160 0 191 15"));
    assert_eq!(n, 1);
    assert!(out.contains("Marked chunk [11, 0] in minecraft:the_nether to be force loaded"));
    assert_eq!(run(&format!("{nether} remove all")).0, 0);
    let (n, out) = run("forceload query");
    assert_eq!(n, 2, "the overworld keeps its chunks");
    assert!(
        out.contains(
            "2 force loaded chunks were found in minecraft:overworld at: [10, 0], [11, 0]"
        )
    );
    assert_eq!(run("forceload add 30000000 0").0, 0);
    assert!(s.game.dims.cur.forced.contains(&[11, 0]));
}

#[test]
fn commands_see_entities_by_the_name_they_show() {
    let mut s = TestServer::new("entity-names");
    crate::cmd_host::bounds_tests::load_square(&mut s.game, 1);
    let mut run = |line: &str| s.game.run_console_capture(line);
    let (n, out) = run("summon minecraft:cow 8 200 8 {CustomName:\"Old Cow\",NoAI:1b}");
    assert_eq!((n, out.trim()), (1, "Summoned new Old Cow"));
    let (_, out) = run("summon minecraft:cow 9 200 8 {NoAI:1b}");
    assert_eq!(out.trim(), "Summoned new Cow");
    assert_eq!(run("execute if entity @e[name=\"Old Cow\"]").0, 1);
    assert_eq!(run("execute if entity @e[name=Cow]").0, 1);
    assert_eq!(run("execute if entity @e[type=cow,name=!Cow]").0, 1);
    run("summon item 8 201 8 {Item:{id:\"minecraft:diamond_block\",count:1}}");
    assert_eq!(run("execute if entity @e[name=\"Block of Diamond\"]").0, 1);
    run("summon falling_block 8 202 8 {BlockState:{Name:\"minecraft:sand\"}}");
    assert_eq!(run("execute if entity @e[name=\"Falling Sand\"]").0, 1);
    run("summon tnt 8 203 8");
    assert_eq!(run("execute if entity @e[name=\"Primed TNT\"]").0, 1);
    let farmer = "{NoAI:1b,VillagerData:{profession:\"minecraft:farmer\",level:2,type:\"minecraft:plains\"}}";
    run(&format!("summon villager 8 204 8 {farmer}"));
    assert_eq!(run("execute if entity @e[name=Farmer]").0, 1);
    let (_, out) = run("kill @e[name=\"Old Cow\"]");
    assert_eq!(out.trim(), "Killed Old Cow");
}

#[test]
fn plugins_leave_an_unloaded_chunk_unsaved() {
    use super::chunk::{LOAD, UNLOAD};
    use crate::plugin_events::fake;
    let (mut s, _, at) = world("host-level-unsaved");
    let far = [(at[0] >> 4) + 30, (at[2] >> 4) + 30];
    let pos = [far[0] << 4, 100, far[1] << 4];
    let chunk = |s: &mut TestServer, kind: i32| {
        let out = call(s, super::op::CHUNK, true, |w| {
            w.int(kind).int(far[0]).int(far[1]).int(1);
        });
        int(&out.expect("chunk call"))
    };
    let gold = magnetite_data::blocks::default_state("minecraft:gold_block").expect("gold");
    let mut left = |answer: u8| {
        assert_eq!(chunk(&mut s, LOAD), 1);
        let [x, y, z] = pos;
        s.game
            .run_console_capture(&format!("setblock {x} {y} {z} gold_block"));
        fake::answer(magnetite_jvm::events::CHUNK_UNLOAD, move |_| vec![answer]);
        assert_eq!(chunk(&mut s, UNLOAD), 1);
        fake::forget();
        assert_eq!(chunk(&mut s, LOAD), 1);
        let found = s.game.with_level(|l| magnetite_block::Level::block(l, pos)) == gold;
        assert_eq!(chunk(&mut s, UNLOAD), 1);
        found
    };
    assert!(!left(1), "the block was never saved");
    assert!(left(0));
}

#[test]
fn a_chunk_unloads_after_the_event_that_asked_for_it() {
    use super::chunk::{LOAD, UNLOAD};
    use crate::world_access::{game_mut, lend, plugin_code};
    let (mut s, _, at) = world("host-level-unload-later");
    let far = [(at[0] >> 4) + 30, (at[2] >> 4) + 30];
    let pos = magnetite_world::ChunkPos::new(far[0], far[1]);
    let host = s.game.host.clone();
    let chunk = |kind: i32| {
        let mut w = WireWriter::new();
        w.int(kind).int(far[0]).int(far[1]).int(1);
        let mut out = WireWriter::new();
        host.level_call(
            super::op::CHUNK,
            0,
            &mut WireReader::new(&w.finish()),
            &mut out,
        )
        .expect("chunk call");
        int(&out.finish())
    };
    crate::world_access::open(&s.game.chunks);
    assert_eq!(plugin_code(&s.game, || chunk(LOAD)), 1);
    let there = |s: &TestServer| s.game.chunks.contains_key(&pos);
    let cow = s.game.summon(
        "minecraft:cow",
        [
            f64::from(far[0] * 16 + 8),
            100.0,
            f64::from(far[1] * 16 + 8),
        ],
    );
    let cow = cow.expect("a cow");
    assert_eq!(lend(&s.game, || chunk(UNLOAD)), 0);
    let later = lend(&s.game, || game_mut(|g| plugin_code(g, || chunk(UNLOAD))));
    assert_eq!(later, Some(0), "an event inside an event waits too");
    assert!(there(&s) && s.game.entities.contains(cow));
    plugin_code(&s.game, || s.game.host.settle());
    assert!(!there(&s) && !s.game.entities.contains(cow));
    assert_eq!(plugin_code(&s.game, || chunk(LOAD)), 1);
    assert_eq!(plugin_code(&s.game, || chunk(UNLOAD)), 1);
    assert!(!there(&s), "nothing waits outside of events");
}

#[test]
fn storms_strike_rods_and_living_things_under_the_sky() {
    let (mut s, pid, y) = crate::mob_world::tests::world("storm-target");
    let y = f64::from(y);
    let mut run = |line: &str| s.game.run_console_capture(line);
    run("weather thunder");
    run("gamemode spectator @a");
    for _ in 0..120 {
        s.tick();
    }
    let (column, top) = ([40.0, 0.0, 40.0], [40.5, y, 40.5]);
    s.game.ensure_chunk(crate::dimension::chunk_of([40, 0, 40]));
    s.game.teleport_entity(pid, Vec3::new(41.5, y, 41.5));
    assert_eq!(s.game.storm_strike(column).map(|f| f.0), Some(top));
    // Things in other worlds are far away.
    let stand = s.game.summon("minecraft:armor_stand", [42.5, y, 40.5]);
    let stand = stand.expect("a stand");
    let strike = |s: &mut TestServer| s.game.storm_strike(column).map(|f| f.0);
    assert_eq!(strike(&mut s), Some([42.5, y, 40.5]));
    s.game.entities.get_mut(stand).expect("a stand").dim = magnetite_data::dims::END;
    assert_eq!(strike(&mut s), Some(top));
    let rod = format!("setblock 50 {} 50 lightning_rod", y as i32);
    s.game.run_console_capture(&rod);
    assert_eq!(strike(&mut s), Some([50.5, y + 1.0, 50.5]));
    s.game.run_console_capture("weather clear");
    for _ in 0..120 {
        s.tick();
    }
    assert_eq!(strike(&mut s), None, "no storm without rain");
}

#[test]
fn every_world_tells_which_chunks_are_loaded() {
    let mut s = TestServer::new("loaded-keys");
    let at = ChunkPos::new(9, -4);
    let nether = crate::dimension::NETHER;
    s.game.plugin_worlds();
    s.game.with_dim(nether, |g| g.ensure_chunk(at));
    s.game.publish_for_plugins();
    let key = crate::plugins::chunk_key(at);
    let world = i32::from(nether);
    let mirror = s.game.host.loaded_chunks(world).expect("a loaded world");
    assert!(mirror.contains(&key));
    let next = ChunkPos::new(10, -4);
    s.game.with_dim(nether, |g| g.ensure_chunk(next));
    world_access::bind(&s.game);
    let now = s.game.host.loaded_chunks(world).expect("a loaded world");
    world_access::unbind();
    assert!(now.contains(&crate::plugins::chunk_key(next)));
}

#[test]
fn a_copper_chest_keeps_its_contents_when_plugins_change_its_kind() {
    let (mut s, _, at) = world("host-level-copper-chest");
    let chest = [at[0] + 6, at[1] + 1, at[2] + 6];
    set(&mut s, chest, "copper_chest");
    let held = [magnetite_protocol::types::ItemStack::new(1, 9)];
    let fill = |l: &mut dyn Level| {
        let be = l.block_entity_mut(chest).expect("a chest");
        magnetite_block::redstone::container::write_items(be, &held);
        be.clone()
    };
    let full = s.game.with_level(|l| fill(l));
    let kinds = [("exposed_copper_chest", 0), ("waxed_copper_chest", 1)];
    for (name, flags) in kinds {
        let write = [chest[0], chest[1], chest[2], state(name) as i32];
        s.game.host.set_blocks(0, &write, flags);
        world_access::open(&s.game.chunks);
        world_access::bind(&s.game);
        let seen = s.game.host.tile_now(0, chest).expect("a loaded chunk");
        world_access::unbind();
        world_access::close();
        assert_eq!(seen, Some((state(name), full.clone())), "{name} waits");
        s.game.apply_block_writes();
        assert_eq!(block(&mut s, chest), state(name));
        let now = s.game.with_level(|l| l.block_entity(chest).cloned());
        assert_eq!(now.as_ref(), Some(&full), "{name}");
    }
}

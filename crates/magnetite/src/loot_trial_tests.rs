// In process checks of the loot command kill context and trial spawner mob tracking.

use crate::game::test_server::TestServer;
use magnetite_block::Level;
use magnetite_command::server::LootReq;
use magnetite_nbt::{Compound, Tag};
use magnetite_world::{BlockEntity, ChunkPos};

fn world(name: &str) -> (TestServer, i32, f64) {
    let mut s = TestServer::new(name);
    for x in -6..=6 {
        for z in -6..=6 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1];
    (s, pid, y)
}

fn summon(s: &mut TestServer, kind: &str, at: [f64; 3]) -> i32 {
    s.game
        .summon(&format!("minecraft:{kind}"), at)
        .expect("summoned")
}

fn names(drops: &[Compound]) -> Vec<String> {
    drops
        .iter()
        .map(|d| d.get("id").and_then(Tag::as_str).unwrap_or("?").to_owned())
        .collect()
}

fn count_of(drops: &[Compound], id: &str) -> i64 {
    drops
        .iter()
        .filter(|d| d.get("id").and_then(Tag::as_str) == Some(id))
        .map(|d| d.get("count").and_then(Tag::as_i64).unwrap_or(1))
        .sum()
}

fn hold(s: &mut TestServer, pid: i32, id: &str, enchants: &[(&str, i32)]) {
    let mut tag = Compound::new();
    tag.insert("id".into(), Tag::String(format!("minecraft:{id}")));
    tag.insert("count".into(), Tag::Int(1));
    let levels = enchants
        .iter()
        .map(|(e, l)| (format!("minecraft:{e}"), Tag::Int(*l)))
        .collect();
    let mut comps = Compound::new();
    comps.insert("minecraft:enchantments".into(), Tag::Compound(levels));
    tag.insert("components".into(), Tag::Compound(comps));
    let stack = magnetite_entity::item_from_nbt(&tag).expect("item");
    let p = s
        .game
        .entities
        .get_mut(pid)
        .and_then(|e| e.player_mut())
        .expect("player");
    let at = p.inventory.selected;
    p.inventory.slots[at] = stack;
}

#[test]
fn loot_kill_takes_the_source_entity_as_the_killer() {
    let (mut s, pid, y) = world("loot-kill");
    let creeper = summon(&mut s, "creeper", [4.5, y, 4.5]);
    let skeleton = summon(&mut s, "skeleton", [6.5, y, 4.5]);
    let disc = |d: &[Compound]| names(d).iter().any(|n| n.contains("music_disc"));
    let at = [0.5, y, 0.5];
    let kill = |killer| LootReq::Entity {
        id: creeper,
        killer,
        at,
    };
    let by_skeleton = s
        .game
        .cmd_loot(&"minecraft:entities/creeper".into(), &kill(Some(skeleton)));
    assert!(disc(&by_skeleton), "{:?}", names(&by_skeleton));
    let by_console = s
        .game
        .cmd_loot(&"minecraft:entities/creeper".into(), &kill(None));
    assert!(!disc(&by_console), "{:?}", names(&by_console));
    // The command source counts through execute as.
    s.game.run_command(
        None,
        "execute as @e[type=minecraft:skeleton,limit=1] run loot give @p kill @e[type=minecraft:creeper,limit=1]",
    );
    let inv = s
        .game
        .entities
        .get(pid)
        .and_then(|e| e.player())
        .map(|p| p.inventory.slots.clone())
        .expect("player");
    let got = inv.iter().any(|i| {
        magnetite_data::registries::ITEM
            .name(i.item as u32)
            .is_some_and(|n| n.contains("music_disc"))
    });
    assert!(got, "the skeleton source makes a disc drop");

    // A player killer brings its weapon.
    let cow = summon(&mut s, "cow", [2.5, y, 6.5]);
    hold(&mut s, pid, "iron_sword", &[("fire_aspect", 1)]);
    let cow_kill = LootReq::Entity {
        id: cow,
        killer: Some(pid),
        at,
    };
    let drops = s.game.cmd_loot(&"minecraft:entities/cow".into(), &cow_kill);
    assert!(
        count_of(&drops, "minecraft:cooked_beef") > 0,
        "{:?}",
        names(&drops)
    );

    // Looting on the main hand of the source raises the counts.
    let blaze = summon(&mut s, "blaze", [2.5, y, 8.5]);
    hold(&mut s, pid, "diamond_sword", &[("looting", 3)]);
    let (mut most, mut rods) = (0, 0);
    let (mut most_console, mut rods_by_mob) = (0, 0);
    for _ in 0..40 {
        let p = s.game.cmd_loot(
            &"minecraft:entities/blaze".into(),
            &LootReq::Entity {
                id: blaze,
                killer: Some(pid),
                at,
            },
        );
        most = most.max(count_of(&p, "minecraft:blaze_rod"));
        rods += count_of(&p, "minecraft:blaze_rod");
        let c = s.game.cmd_loot(
            &"minecraft:entities/blaze".into(),
            &LootReq::Entity {
                id: blaze,
                killer: None,
                at,
            },
        );
        most_console = most_console.max(count_of(&c, "minecraft:blaze_rod"));
        let m = s.game.cmd_loot(
            &"minecraft:entities/blaze".into(),
            &LootReq::Entity {
                id: blaze,
                killer: Some(skeleton),
                at,
            },
        );
        rods_by_mob += count_of(&m, "minecraft:blaze_rod");
    }
    assert!(
        rods > 0 && most > 1,
        "looting three gives more rods, at most {most}"
    );
    // Blaze rods need a player killer.
    assert_eq!(most_console, 0);
    assert_eq!(rods_by_mob, 0);
}

fn spawner_data(s: &mut TestServer, at: [i32; 3]) -> Compound {
    s.game
        .with_level(|l| l.block_entity(at).map(|b| b.data.clone()))
        .expect("spawner")
}

fn mobs_of(data: &Compound) -> Vec<(u128, i32)> {
    let ids = match data.get("mm_mob_ids") {
        Some(Tag::IntArray(a)) => a.clone(),
        _ => Vec::new(),
    };
    match data.get("current_mobs") {
        Some(Tag::List(l)) => l
            .iter()
            .enumerate()
            .filter_map(|(i, t)| match t {
                Tag::IntArray(a) if a.len() == 4 => Some((
                    (a[0] as u32 as u128) << 96
                        | (a[1] as u32 as u128) << 64
                        | (a[2] as u32 as u128) << 32
                        | a[3] as u32 as u128,
                    ids.get(i).copied().unwrap_or(0),
                )),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn spawner_tick(s: &mut TestServer, at: [i32; 3]) {
    s.game.world.game_time += 1;
    s.game
        .with_level(|l| magnetite_block::blocks::tick_trial_spawner(l, at));
}

#[test]
fn trial_spawner_tracks_its_mobs_anywhere_in_the_world() {
    let (mut s, _, y) = world("trial-track");
    let at = [3, y.floor() as i32, 0];
    let spawner = magnetite_data::blocks::default_state("trial_spawner").expect("block");
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, spawner, 3);
        let mut data = Compound::new();
        data.insert(
            "normal_config".into(),
            Tag::String("minecraft:trial_chamber/melee/zombie/normal".into()),
        );
        l.set_block_entity(
            at,
            BlockEntity {
                kind: "minecraft:trial_spawner".into(),
                data,
            },
        );
    });
    let mut tracked = Vec::new();
    for _ in 0..200 {
        spawner_tick(&mut s, at);
        tracked = mobs_of(&spawner_data(&mut s, at));
        if tracked.len() == 2 {
            break;
        }
    }
    assert_eq!(tracked.len(), 2, "the spawner saw the player and spawned");
    // Each spawned mob is in the world under the id the spawner remembers.
    for &(uuid, id) in &tracked {
        let e = s.game.entities.get(id).expect("spawned mob");
        assert_eq!(e.uuid.as_u128(), uuid);
    }
    let (a, b) = (tracked[0].1, tracked[1].1);
    // Forty two blocks off on the diagonal is still in the tracking range.
    if let Some(e) = s.game.entities.get_mut(a) {
        e.pos.x = f64::from(at[0]) + 30.5;
        e.pos.y = f64::from(at[1]);
        e.pos.z = f64::from(at[2]) + 30.5;
    }
    s.game.rehome(a);
    spawner_tick(&mut s, at);
    assert_eq!(mobs_of(&spawner_data(&mut s, at)).len(), 2);
    // A mob in another dimension stops counting and delays the next spawn.
    if let Some(e) = s.game.entities.get_mut(a) {
        e.dim = crate::dimension::NETHER;
    }
    spawner_tick(&mut s, at);
    let data = spawner_data(&mut s, at);
    assert_eq!(mobs_of(&data).iter().map(|m| m.1).collect::<Vec<_>>(), [b]);
    let next = data.get("next_mob_spawns_at").and_then(Tag::as_i64);
    assert_eq!(next, Some(s.game.world.game_time + 20));
    // An unloaded mob stops counting too.
    s.game.remove_entity(b, magnetite_entity::Gone::Unload);
    spawner_tick(&mut s, at);
    assert!(mobs_of(&spawner_data(&mut s, at)).is_empty());
}

// A trial spawner block with its configs at a block.
fn place_spawner(s: &mut TestServer, at: [i32; 3], ominous: bool) {
    let spawner = magnetite_data::blocks::default_state("trial_spawner").expect("block");
    let spawner =
        magnetite_block::state::with(spawner, "ominous", if ominous { "true" } else { "false" });
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, spawner, 3);
        let mut data = Compound::new();
        for (key, id) in [
            (
                "normal_config",
                "minecraft:trial_chamber/melee/zombie/normal",
            ),
            (
                "ominous_config",
                "minecraft:trial_chamber/melee/zombie/ominous",
            ),
        ] {
            data.insert(key.into(), Tag::String(id.into()));
        }
        l.set_block_entity(
            at,
            BlockEntity {
                kind: "minecraft:trial_spawner".into(),
                data,
            },
        );
    });
}

// Ticks the spawner until it tracks a number of mobs.
fn spawn_wave(s: &mut TestServer, at: [i32; 3], mobs: usize) -> Vec<(u128, i32)> {
    for _ in 0..300 {
        spawner_tick(s, at);
        let tracked = mobs_of(&spawner_data(s, at));
        if tracked.len() >= mobs {
            return tracked;
        }
    }
    panic!("the spawner spawned no wave");
}

#[test]
fn ominous_trial_mobs_wear_their_table_gear_on_top_of_their_own() {
    use magnetite_entity::mob::equip;
    let (mut s, _, y) = world("trial-gear");
    let at = [3, y.floor() as i32, 0];
    place_spawner(&mut s, at, true);
    let (_, id) = spawn_wave(&mut s, at, 1)[0];
    let e = s.game.entities.get(id).expect("spawned zombie");
    let hand = e.equipment(equip::MAINHAND);
    let name = magnetite_data::registries::ITEM
        .name(hand.item as u32)
        .unwrap_or("");
    assert!(name.ends_with("_sword"), "held {name}");
    // The config keeps the whole table gear on death.
    let m = e.mob().expect("a mob");
    assert_eq!(m.x.equip.drop[equip::MAINHAND], 0.0);
    assert!(m.x.equip.done, "its own spawn gear came first");
}

#[test]
fn a_wave_turned_ominous_drops_the_gear_it_kept() {
    use magnetite_entity::mob::equip;
    let (mut s, pid, y) = world("trial-omen");
    let at = [3, y.floor() as i32, 0];
    place_spawner(&mut s, at, false);
    let wave = spawn_wave(&mut s, at, 1);
    let (_, mob) = wave[0];
    let diamond = magnetite_inventory::stack::make("minecraft:diamond", 1);
    if let Some(e) = s.game.entities.get_mut(mob) {
        e.set_equipment(equip::OFFHAND, diamond.clone());
        if let Some(m) = e.mob_mut() {
            m.x.equip.drop[equip::OFFHAND] = 2.0;
        }
    }
    // Trial omen on the player makes the next detection turn the spawner ominous.
    let tick = s.game.tick;
    let mut fx = Vec::new();
    if let Some(p) = s.game.entities.get_mut(pid) {
        let omen = crate::survival::effects::ActiveEffect::named("trial_omen", 0, 6000)
            .expect("trial omen");
        let why = magnetite_entity::entity_events::EffectCause::of(
            magnetite_entity::entity_events::cause::UNKNOWN,
        );
        crate::survival::effects::add_effect(p, omen, why, tick, &mut fx);
    }
    s.game.apply_effects(fx);
    for _ in 0..40 {
        spawner_tick(&mut s, at);
        if s.game.entities.get(mob).is_none() {
            break;
        }
    }
    assert!(s.game.entities.get(mob).is_none(), "the old wave burned");
    let dropped = s.game.entities.ids().into_iter().any(|id| {
        s.game
            .entities
            .get(id)
            .and_then(|e| e.item())
            .is_some_and(|i| i.stack.item == diamond.item)
    });
    assert!(dropped, "the kept diamond dropped first");
}

#[test]
fn the_tool_of_the_loot_command_keeps_its_enchantments() {
    let (mut s, pid, y) = world("loot-tool");
    s.game
        .run_console_capture(&format!("setblock 3 {y} 3 minecraft:stone"));
    for (tool, drop) in [
        ("diamond_pickaxe", "minecraft:cobblestone"),
        (
            "diamond_pickaxe[enchantments={silk_touch:1}]",
            "minecraft:stone",
        ),
    ] {
        s.game.run_console_capture("clear @a");
        s.game
            .run_console_capture(&format!("loot give @a mine 3 {y} 3 {tool}"));
        let p = s.game.ent(pid).and_then(|e| e.player()).expect("a player");
        let got = magnetite_data::registries::ITEM.id(drop).map(|i| i as i32);
        assert!(
            p.inventory.slots.iter().any(|i| Some(i.item) == got),
            "{drop}"
        );
    }
}

#[test]
fn trial_mobs_need_room_but_no_darkness() {
    let (mut s, _, y) = world("trial-room");
    let y = y.floor() as i32;
    s.game.run_console_capture("time set noon");
    let at = [3.5, f64::from(y), 0.5];
    let spawn = |s: &mut TestServer| {
        let mob = magnetite_block::TrialMob {
            kind: "minecraft:zombie",
            at,
            data: Compound::new(),
            plain: true,
            gear: Vec::new(),
        };
        s.game.with_level(|l| {
            let lit = l.trial_spot("minecraft:zombie", [3, y, 0]);
            (lit, l.spawn_trial_mob(mob).is_some())
        })
    };
    assert_eq!(spawn(&mut s), (true, true));
    s.game
        .run_console_capture(&format!("setblock 3 {} 0 water", y + 1));
    assert!(!spawn(&mut s).1, "its head is in water");
}

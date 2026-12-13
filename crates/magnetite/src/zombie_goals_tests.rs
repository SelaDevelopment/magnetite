use crate::game::test_server::TestServer;
use magnetite_block::state as bs;

// A night world with a creative player the mobs leave alone.
fn night(name: &str) -> (TestServer, [f64; 3]) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    s.ingest();
    s.game.run_console_capture("gamemode creative @a");
    s.game.run_console_capture("time set midnight");
    s.game.run_console_capture("gamerule advance_time false");
    let sp = s.game.spawn;
    (s, [sp[0].floor() + 0.5, sp[1], sp[2].floor() + 0.5])
}

fn target(s: &TestServer, id: i32) -> Option<i32> {
    s.game
        .ent(id)
        .and_then(|e| e.mob())
        .and_then(|m| m.x.target)
}

#[test]
fn zombies_and_frostbites_walk_to_a_turtle_egg_and_break_it() {
    for kind in ["zombie", "frostbite"] {
        let (mut s, sp) = night(&format!("{kind}-egg"));
        let egg = [sp[0] as i32 + 10, sp[1] as i32, sp[2] as i32 + 10];
        let [x, y, z] = [sp[0] as i32, sp[1] as i32, sp[2] as i32];
        // A flat open floor keeps the walk the same whatever the terrain.
        let floor = format!(
            "fill {} {} {} {} {} {} stone",
            x + 4,
            y - 1,
            z + 4,
            x + 18,
            y - 1,
            z + 18
        );
        let open = format!(
            "fill {} {} {} {} {} {} air",
            x + 4,
            y,
            z + 4,
            x + 18,
            y + 3,
            z + 18
        );
        for _ in 0..40 {
            s.tick();
        }
        let (r, out) = s.game.run_console_capture(&floor);
        assert!(r > 0, "{floor} {out}");
        s.game.run_console_capture(&open);
        let state = magnetite_data::blocks::default_state("minecraft:turtle_egg").unwrap();
        s.game.set_blocks_with_light(&[(egg, state)]);
        assert_eq!(
            s.game.cmd_block(egg).map(bs::name),
            Some("minecraft:turtle_egg")
        );
        s.game
            .summon(
                &format!("minecraft:{kind}"),
                [sp[0] + 13.0, sp[1], sp[2] + 13.0],
            )
            .expect("mob");
        let mut broke = false;
        // Strolls come before eggs for a frostbite, so it needs several tries.
        for _ in 0..8000 {
            s.tick();
            if s.game.cmd_block(egg).map(bs::name) != Some("minecraft:turtle_egg") {
                broke = true;
                break;
            }
        }
        assert!(broke, "the {kind} broke the egg");
    }
}

#[test]
fn zombies_hunt_villagers() {
    let (mut s, sp) = night("zombie-villager");
    let villager = s
        .game
        .summon("minecraft:villager", [sp[0], sp[1], sp[2] + 12.0])
        .expect("villager");
    let zombie = s
        .game
        .summon("minecraft:zombie", [sp[0] + 4.0, sp[1], sp[2] + 12.0])
        .expect("zombie");
    let mut seen = false;
    for _ in 0..60 {
        s.tick();
        seen |= target(&s, zombie) == Some(villager);
    }
    assert!(seen, "the zombie takes the villager as its target");
}

#[test]
fn a_drowned_hunts_players_on_land_only_at_night() {
    let (mut s, sp) = night("drowned-day");
    let pid = *s.game.views.keys().next().expect("player");
    s.game.run_console_capture("gamemode survival @a");
    s.game.run_console_capture("time set noon");
    let drowned = s
        .game
        .summon("minecraft:drowned", [sp[0] + 4.0, sp[1], sp[2]])
        .expect("drowned");
    // A helmet keeps it from burning while it looks around.
    s.game.run_console_capture(
        "item replace entity @e[type=drowned] armor.head with minecraft:leather_helmet",
    );
    for _ in 0..60 {
        s.tick();
        assert_ne!(
            target(&s, drowned),
            Some(pid),
            "by day a drowned leaves a dry player alone"
        );
    }
    s.game.run_console_capture("time set midnight");
    let mut seen = false;
    for _ in 0..60 {
        s.tick();
        seen |= target(&s, drowned) == Some(pid);
    }
    assert!(seen, "at night it hunts on land too");
}

#[test]
fn a_husk_runs_a_villager_through_with_its_spear() {
    let (mut s, sp) = night("husk-spear");
    let villager = s
        .game
        .summon("minecraft:villager", [sp[0] + 8.0, sp[1], sp[2] + 12.0])
        .expect("villager");
    s.game
        .run_console_capture("data merge entity @e[type=villager,limit=1] {NoAI:1b}");
    let husk = s
        .game
        .summon("minecraft:husk", [sp[0], sp[1], sp[2] + 12.0])
        .expect("husk");
    s.game
        .run_console_capture("item replace entity @e[type=husk] weapon with minecraft:iron_spear");
    let health = |s: &TestServer| s.game.ent(villager).and_then(|e| e.mob()).map(|m| m.health);
    let before = health(&s);
    let (mut raised, mut hurt) = (false, false);
    for _ in 0..400 {
        s.tick();
        raised |= s.game.ent(husk).is_some_and(|e| e.using_item());
        hurt |= health(&s) != before;
        if hurt {
            break;
        }
    }
    assert!(raised, "the husk holds its spear out");
    assert!(hurt, "the charge hurts the villager");
}

#[test]
fn claimed_village_points_are_found_for_the_walk_of_zombies() {
    let (mut s, sp) = night("village-points");
    for _ in 0..3 {
        s.tick();
    }
    let at = [sp[0] as i32 + 3, sp[1] as i32, sp[2] as i32 + 3];
    let composter = magnetite_data::blocks::default_state("composter").expect("composter");
    s.game
        .with_level(|l| magnetite_block::set_block(l, at, composter, magnetite_block::flags::ALL));
    let near = [at[0] + 4, at[1], at[2]];
    let found = |s: &TestServer, from, radius| {
        let mut out = Vec::new();
        s.game.dims.cur.pois.village_points(from, radius, &mut out);
        out
    };
    assert!(found(&s, near, 10).is_empty(), "nobody claimed it yet");
    assert!(s.game.dims.cur.pois.take(at));
    assert_eq!(found(&s, near, 10), [at]);
    assert!(found(&s, near, 3).is_empty());
}

#[test]
fn door_breakers_keep_their_switch_when_saved() {
    let (mut s, sp) = night("door-switch");
    let zombie = s
        .game
        .summon("minecraft:zombie", [sp[0], sp[1], sp[2] + 12.0])
        .expect("zombie");
    s.game
        .run_console_capture("data merge entity @e[type=zombie,limit=1] {CanBreakDoors:1b}");
    let has_goal = |s: &TestServer| {
        let goals = s
            .game
            .ent(zombie)
            .and_then(|e| e.mob())
            .map(|m| m.goal_infos());
        goals.is_some_and(|g| g.iter().any(|g| g.key == "break_door"))
    };
    s.tick();
    s.tick();
    assert!(s.game.ent(zombie).is_some_and(|e| e.breaks_doors()));
    assert!(has_goal(&s));
    s.game
        .run_console_capture("data merge entity @e[type=zombie,limit=1] {CanBreakDoors:0b}");
    for _ in 0..3 {
        s.tick();
    }
    assert!(!has_goal(&s));
}

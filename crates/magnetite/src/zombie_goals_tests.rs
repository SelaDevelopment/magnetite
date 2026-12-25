use crate::game::test_server::TestServer;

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

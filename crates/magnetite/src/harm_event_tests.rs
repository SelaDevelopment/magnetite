// The cause, damager and source plugins see for hits by blocks, weather, effects and commands.

use super::hook_event_tests::{click, command, spot, ticks};
use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{artifacts, watchdog};
use magnetite_world::ChunkPos;
use std::path::PathBuf;

#[test]
fn hits_tell_plugins_their_cause_and_what_dealt_them() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "hits_tell_plugins_their_cause_and_what_dealt_them",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    // A deadlock would hang the whole test binary, so a watchdog ends it instead.
    let alive = watchdog("harm event");
    let mut s = TestServer::with_config("harm-events", |c| {
        c.plugins = true;
        c.libraries_dir = bundle.display().to_string();
        c.plugins_dir = c.server_dir.join("plugins").display().to_string();
    });
    for x in -3..=3 {
        for z in -3..=3 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    let plugins = PathBuf::from(&s.game.config.plugins_dir);
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::copy(&plugin, plugins.join(plugin.file_name().unwrap())).unwrap();
    crate::world_access::open(&s.game.chunks);
    crate::plugin_events::mark_main();
    s.game.start_bridge();
    let bridge = s.game.bridge.expect("the bridge starts");
    s.join(0, 1, false);
    ticks(&mut s, 5);
    let id = *s.game.views.keys().next().expect("p0 joined");
    // The client confirmed the join teleport, so its clicks count.
    if let Some(p) = s.game.entities.get_mut(id).and_then(|e| e.player_mut()) {
        p.awaiting_teleport = None;
    }
    s.drain();
    command(&mut s, id, "mt harm on", "harm on");
    let at = s.game.entities.get(id).expect("p0").pos;
    let f = [at.x, at.y, at.z].map(|v| v.floor() as i32);
    // Each victim has its own kind and its own cell far enough from the others.
    let cell = |dx: i32, dy: i32| [f[0] + dx, f[1] + dy, f[2] - 12];
    let set = |s: &mut TestServer, p: [i32; 3], block: &str| {
        s.game
            .run_command(None, &format!("setblock {} minecraft:{block}", spot(p)));
    };
    let summon = |s: &mut TestServer, kind: &str, p: [i32; 3]| {
        let mid = [
            f64::from(p[0]) + 0.5,
            f64::from(p[1]),
            f64::from(p[2]) + 0.5,
        ];
        s.game.summon(&format!("minecraft:{kind}"), mid).unwrap()
    };
    let (cactus, lava, magma) = (cell(0, 0), cell(6, 0), cell(12, -1));
    set(&mut s, [cactus[0], cactus[1] - 1, cactus[2]], "sand");
    set(&mut s, cactus, "cactus");
    set(&mut s, lava, "lava");
    set(&mut s, magma, "magma_block");
    summon(&mut s, "cow", cactus);
    summon(&mut s, "pig", lava);
    summon(&mut s, "sheep", cell(12, 0));
    summon(&mut s, "chicken", cell(18, -300));
    let rabbit = summon(&mut s, "rabbit", cell(24, 0));
    summon(&mut s, "camel", cell(-6, 0));
    summon(&mut s, "llama", cell(-18, 0));
    let run = |s: &mut TestServer, line: &str| s.game.run_command(None, line);
    // Without AI the horse stays below the anvil.
    let horse = format!("summon minecraft:horse {} {{NoAI:1b}}", spot(cell(-12, 0)));
    run(&mut s, &horse);
    run(&mut s, "effect give @e[type=rabbit] minecraft:poison 10 2");
    let bolt = format!("summon minecraft:lightning_bolt {}", spot(cell(-6, 0)));
    run(&mut s, &bolt);
    let anvil = format!(
        "summon minecraft:falling_block {} {{BlockState:{{Name:\"minecraft:anvil\"}},\
         HurtEntities:1b,FallHurtAmount:2.0f,FallHurtMax:40,Time:1}}",
        spot(cell(-12, 6))
    );
    run(&mut s, &anvil);
    ticks(&mut s, 60);
    run(&mut s, "kill @e[type=llama]");
    // A pearl that landed hurts whoever threw it, the source itself names nobody.
    let pearl = summon(&mut s, "snowball", cell(24, 3));
    let here = magnetite_entity::Vec3::ZERO;
    let src =
        magnetite_entity::DamageSource::projectile("minecraft:ender_pearl", None, false, here);
    s.game.hurt_entity(rabbit, src.shown_as(pearl), 1000.0);
    // An anchor blows up in the overworld next to the player and is gone by the time it hurts.
    let anchor = [f[0] + 1, f[1], f[2]];
    set(&mut s, anchor, "respawn_anchor[charges=1]");
    click(&mut s, id, anchor);
    ticks(&mut s, 2);

    let dump = command(&mut s, id, "mt harm", "harm ");
    let seen: Vec<&str> = dump.trim_start_matches("harm ").split(" | ").collect();
    let alone = "direct none behind none";
    for want in [
        format!("COW CONTACT cactus by block CACTUS {} lost none {alone}", spot(cactus)),
        format!("PIG LAVA lava by block LAVA {} lost none {alone}", spot(lava)),
        format!("SHEEP CONTACT hot_floor by block MAGMA_BLOCK {} lost none {alone}", spot(magma)),
        format!("CHICKEN VOID out_of_world by block none lost none {alone}"),
        format!("RABBIT POISON magic by nothing {alone}"),
        format!("CAMEL LIGHTNING lightning_bolt by entity LIGHTNING_BOLT {alone}"),
        "HORSE FALLING_BLOCK falling_anvil by entity FALLING_BLOCK direct FALLING_BLOCK behind FALLING_BLOCK".into(),
        format!("LLAMA KILL generic_kill by nothing {alone}"),
        format!("RABBIT PROJECTILE ender_pearl by entity SNOWBALL {alone}"),
        format!("blast RESPAWN_ANCHOR {}", spot(anchor)),
        format!(
            "PLAYER BLOCK_EXPLOSION bad_respawn_point by block none lost RESPAWN_ANCHOR {} {alone}",
            spot(anchor)
        ),
        "died bad_respawn_point after BLOCK_EXPLOSION".into(),
    ] {
        assert!(seen.contains(&want.as_str()), "{want} in {seen:#?}");
    }
    bridge.shutdown();
    drop(alive);
}

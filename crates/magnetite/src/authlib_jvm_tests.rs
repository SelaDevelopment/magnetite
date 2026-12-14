// Mojang authlib objects for plugins with the real jar. Needs cargo xtask java and one JVM.

use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{artifacts, watchdog};
use magnetite_protocol::packets::play::{self, SystemChat};
use magnetite_protocol::types::{ComponentValue, ProfileData, ResolvableProfile};
use magnetite_protocol::{Decode, Packet};
use magnetite_world::ChunkPos;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

// The textures values of the test plugin.
const TEXTURES: &str = "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvNmQ2MTY3NmU2NTc0Njk3NDY1In19fQ==";
const OTHER: &str = "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvNjg2NTYxNjQ3MyJ9fX0=";

/// The authlib jar cached for tests, from the plugin cache or the vanilla extract. None if absent.
pub(crate) fn cached_jar() -> Option<PathBuf> {
    let generated = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generated");
    [
        generated.join(format!("plugin-cache/authlib-{}.jar", super::VERSION)),
        generated.join("bundler/libraries").join(super::PATH),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

fn chat(s: &mut TestServer) -> Vec<String> {
    let mut out = Vec::new();
    for b in s.packets(0) {
        let mut r = b.as_slice();
        if magnetite_protocol::read_varint(&mut r).ok() == Some(SystemChat::ID)
            && let Ok(c) = SystemChat::decode(&mut r)
        {
            out.push(magnetite_command::lang::render(&c.message));
        }
    }
    out
}

// The textures property of a profile component, value and signature.
fn textures(profile: &ResolvableProfile) -> Option<(String, Option<String>)> {
    let props = match &profile.profile {
        ProfileData::Full(g) => &g.properties,
        ProfileData::Partial(p) => &p.properties,
    };
    props
        .iter()
        .find(|p| p.name == "textures")
        .map(|p| (p.value.clone(), p.signature.clone()))
}

fn slot_textures(s: &mut TestServer, id: i32, slot: usize) -> Option<(String, Option<String>)> {
    let e = s.game.entities.get(id)?;
    let stack = &e.player()?.inventory.slots[slot];
    match magnetite_inventory::stack::component(stack, "profile") {
        Some(ComponentValue::Profile(p)) => textures(p),
        _ => None,
    }
}

#[test]
fn plugins_get_authlib_profiles_backed_by_rust() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "plugins_get_authlib_profiles_backed_by_rust",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    let Some(jar) = cached_jar() else {
        magnetite_data::skip_test("the authlib jar is missing, run cargo xtask extract");
        return;
    };
    let alive = watchdog("authlib");
    let libs = std::env::temp_dir().join(format!("magnetite-authlib-libs-{}", std::process::id()));
    let libs = crate::vanilla::jvm_test_libs::with_authlib(&bundle, &libs, &jar);
    let mut s = TestServer::with_config("authlib", |c| {
        c.plugins = true;
        c.libraries_dir = libs.display().to_string();
        c.plugins_dir = c.server_dir.join("plugins").display().to_string();
    });
    for x in -2..=2 {
        for z in -2..=2 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    let plugins = PathBuf::from(&s.game.config.plugins_dir);
    fs::create_dir_all(&plugins).unwrap();
    fs::copy(&plugin, plugins.join(plugin.file_name().unwrap())).unwrap();
    crate::world_access::open(&s.game.chunks);
    crate::plugin_events::mark_main();
    s.game.start_bridge();
    assert!(s.game.bridge.is_some(), "the bridge did not start");
    // The player joins with a signed skin.
    s.join(0, 1, true);
    for _ in 0..5 {
        s.tick();
    }
    let id = *s.game.views.keys().next().expect("p0 joined");
    s.drain();
    s.game.views[&id]
        .link
        .inbound
        .push(play::Inbound::ChatCommand("mt authlib".into()));
    let mut lines = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60)
        && !lines.iter().any(|l: &String| l == "auth done")
    {
        s.tick();
        lines.extend(chat(&mut s).into_iter().filter(|l| l.starts_with("auth ")));
        std::thread::sleep(Duration::from_millis(5));
    }
    for _ in 0..3 {
        s.tick();
    }
    drop(alive);
    assert!(
        !lines.iter().any(|l| l.starts_with("auth failed")),
        "{lines:#?}"
    );
    let want = [
        "auth present true",
        "auth player true true 400 684",
        "auth handle com.destroystokyo.paper.profile.CraftPlayerProfile 684",
        "auth copy true",
        "auth skin empty true null false",
        "auth skin http://textures.minecraft.net/texture/6d61676e6574697465 CLASSIC null",
        "auth skin changed http://textures.minecraft.net/texture/abc SLIM http://textures.minecraft.net/texture/def",
        "auth skin other host refused",
        "auth skin signed true",
        "auth skin saved true true",
        "auth skin cleared true 0",
        "auth meta class org.bukkit.craftbukkit.inventory.CraftMetaSkull",
        "auth meta field true",
        "auth meta read true",
        "auth meta method true",
        "auth owner 684",
        "auth block class org.bukkit.craftbukkit.block.CraftSkull true",
        "auth block update true",
        "auth block true",
        "auth block read true",
        "auth done",
    ];
    for w in want {
        assert!(lines.iter().any(|l| l == w), "missing {w:?} in {lines:#?}");
    }
    // The heads are real Rust items whose profile component carries the textures.
    assert_eq!(
        slot_textures(&mut s, id, 0),
        Some((TEXTURES.to_string(), None))
    );
    assert_eq!(
        slot_textures(&mut s, id, 1),
        Some((OTHER.to_string(), None))
    );
    assert_eq!(
        slot_textures(&mut s, id, 2),
        Some(("e".repeat(400), Some("s".repeat(684))))
    );
    // The placed head's block entity has the textures the plugin put in the profile field.
    let at: Vec<i32> = lines
        .iter()
        .find_map(|l| l.strip_prefix("auth block at "))
        .expect("block position")
        .split(' ')
        .map(|n| n.parse().expect("coordinate"))
        .collect();
    let be = s
        .game
        .with_level(|l| magnetite_block::Level::block_entity(l, [at[0], at[1], at[2]]).cloned())
        .expect("skull block entity");
    let props = be
        .data
        .get("profile")
        .and_then(magnetite_nbt::Tag::as_compound)
        .and_then(|p| p.get("properties"))
        .cloned();
    let Some(magnetite_nbt::Tag::List(props)) = props else {
        panic!("no profile properties in {:?}", be.data);
    };
    assert!(
        props.iter().any(|p| p
            .as_compound()
            .and_then(|c| c.get("value"))
            .and_then(magnetite_nbt::Tag::as_str)
            == Some(TEXTURES)),
        "{props:?}"
    );
    let _ = fs::remove_dir_all(&libs);
}

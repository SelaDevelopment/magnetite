// In process checks of mannequin and wither bar properties and ranged attacks.

use super::super::{Val, apply, read};
use crate::game::test_server::TestServer;
use magnetite_command::rules::{Value, id as rule};
use magnetite_nbt::Tag;
use magnetite_protocol::packets::play::{BossEvent, BossEventOp};
use magnetite_protocol::{Decode, Packet};

fn world(name: &str) -> (TestServer, i32, f64) {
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
    let y = s.game.spawn[1].floor();
    (s, id, y)
}

fn get(s: &mut TestServer, id: i32, key: &str) -> Option<Val> {
    // Safe because the test runs alone with no stage running.
    let e = unsafe { s.game.entities.get_shared(id) }?;
    read(&s.game, e, key)
}

fn set(s: &mut TestServer, id: i32, key: &str, v: Val) -> bool {
    apply(&mut s.game, id, key, &v).is_some()
}

fn text(s: &str) -> Val {
    Val::Text(s.into())
}

fn spawn(s: &mut TestServer, kind: &str, x: f64, y: f64) -> i32 {
    s.game
        .summon(&format!("minecraft:{kind}"), [x, y, 0.5])
        .expect("spawn")
}

fn json(v: Option<Val>) -> serde_json::Value {
    match v {
        Some(Val::Text(t)) => serde_json::from_str(&t).expect("json"),
        other => panic!("not text {other:?}"),
    }
}

fn count(s: &TestServer, kind: &str) -> usize {
    s.game
        .entities
        .ids()
        .into_iter()
        .filter(|&i| s.game.ent(i).is_some_and(|e| e.kind.name == kind))
        .count()
}

// The boss bar packets player zero got since the last look.
fn bars(s: &mut TestServer) -> Vec<BossEventOp> {
    let mut out = Vec::new();
    for b in s.packets(0) {
        let mut r = b.as_slice();
        if magnetite_protocol::read_varint(&mut r).ok() == Some(BossEvent::ID)
            && let Ok(p) = BossEvent::decode(&mut r)
        {
            out.push(p.op);
        }
    }
    out
}

#[test]
fn mannequins_keep_profile_label_hand_and_layers() {
    let (mut s, _, y) = world("figure-mannequin");
    let m = spawn(&mut s, "mannequin", 2.5, y);
    assert_eq!(json(get(&mut s, m, "profile")), serde_json::json!({}));
    let label = json(get(&mut s, m, "description"));
    assert_eq!(label["translate"], "entity.minecraft.mannequin.label");
    let profile = serde_json::json!({
        "name": "Steve",
        "id": "8667ba71-b85a-4004-af54-457a9734eed7",
        "properties": [{"name": "textures", "value": "abc", "signature": "sig"}],
        "model": "slim"
    });
    assert!(set(&mut s, m, "profile", text(&profile.to_string())));
    assert_eq!(json(get(&mut s, m, "profile")), profile);
    assert!(!set(&mut s, m, "profile", text("{\"id\":\"nope\"}")));
    assert!(set(&mut s, m, "description", text("{\"text\":\"Shop\"}")));
    let label = match get(&mut s, m, "description") {
        Some(Val::Text(t)) => magnetite_text::Component::from_json_str(&t),
        other => panic!("label {other:?}"),
    };
    assert_eq!(label, magnetite_text::Component::text("Shop"));
    assert_eq!(get(&mut s, m, "main_hand"), Some(Val::Long(1)));
    assert!(set(&mut s, m, "main_hand", Val::Long(0)));
    assert!(!set(&mut s, m, "main_hand", Val::Long(2)));
    assert_eq!(get(&mut s, m, "skin_parts"), Some(Val::Long(0x7f)));
    assert!(set(&mut s, m, "skin_parts", Val::Long(1 | 4)));
    assert!(set(&mut s, m, "immovable", Val::Long(1)));
    // The save holds what plugins set.
    let saved =
        magnetite_entity::nbt::entity_to_nbt(s.game.entities.get_mut(m).expect("mannequin"))
            .expect("saved");
    let p = saved
        .get("profile")
        .and_then(Tag::as_compound)
        .expect("profile");
    assert_eq!(p.get("name").and_then(Tag::as_str), Some("Steve"));
    assert_eq!(p.get("model").and_then(Tag::as_str), Some("slim"));
    let hidden: Vec<&str> = match saved.get("hidden_layers") {
        Some(Tag::List(l)) => l.iter().filter_map(Tag::as_str).collect(),
        other => panic!("layers {other:?}"),
    };
    assert_eq!(
        hidden,
        [
            "jacket",
            "right_sleeve",
            "left_pants_leg",
            "right_pants_leg",
            "hat"
        ]
    );
    assert_eq!(saved.get("main_hand").and_then(Tag::as_str), Some("left"));
    assert_eq!(saved.get("pose").and_then(Tag::as_str), Some("standing"));
    assert_eq!(saved.get("immovable"), Some(&Tag::from(true)));
    assert!(saved.contains_key("description"));
    assert!(!saved.contains_key("hide_description"));
    // A load gives the same mannequin back.
    let back = magnetite_entity::nbt::entity_from_tag(&saved, 9999).expect("loaded");
    let original = s.game.ent(m).expect("mannequin");
    assert_eq!(back.mannequin_profile(), original.mannequin_profile());
    assert_eq!(
        back.mannequin_description(),
        original.mannequin_description()
    );
    assert!(back.mannequin_immovable());
    // An empty label hides it.
    assert!(set(&mut s, m, "description", text("")));
    assert_eq!(get(&mut s, m, "description"), Some(text("")));
    let saved =
        magnetite_entity::nbt::entity_to_nbt(s.game.entities.get_mut(m).expect("mannequin"))
            .expect("saved");
    assert_eq!(saved.get("hide_description"), Some(&Tag::from(true)));
    assert!(!saved.contains_key("description"));
    // Other mobs have none of it.
    let cow = spawn(&mut s, "cow", 6.5, y);
    assert_eq!(get(&mut s, cow, "profile"), None);
    assert!(!set(&mut s, cow, "main_hand", Val::Long(0)));
}

#[test]
fn withers_show_their_bar_to_trackers_and_take_plugin_changes() {
    let (mut s, pid, y) = world("figure-wither-bar");
    s.game.run_command(None, "gamemode creative p0");
    let w = spawn(&mut s, "wither", 6.5, y);
    s.game.entities.get_mut(w).expect("wither").charge_wither();
    for _ in 0..4 {
        s.tick();
    }
    let ops = bars(&mut s);
    let add = ops.iter().find_map(|o| match o {
        BossEventOp::Add {
            name,
            color,
            overlay,
            flags,
            ..
        } => Some((name.clone(), *color, *overlay, *flags)),
        _ => None,
    });
    let (name, color, overlay, flags) = add.expect("the tracking player got the bar");
    assert_eq!(
        name,
        magnetite_text::Component::translate("entity.minecraft.wither", Vec::new())
    );
    assert_eq!(
        (color, overlay, flags),
        (5, 0, 1),
        "purple, darkening the sky"
    );
    assert_eq!(get(&mut s, w, "bar_players"), Some(text(&pid.to_string())));
    // The bar follows the charge of a new wither.
    let progress = |s: &mut TestServer| match get(s, w, "bar_progress") {
        Some(Val::Double(p)) => p,
        other => panic!("progress {other:?}"),
    };
    let first = progress(&mut s);
    assert!(first > 0.0 && first < 0.2, "{first}");
    assert!(
        ops.iter()
            .any(|o| matches!(o, BossEventOp::UpdateProgress(_)))
    );
    // Plugin changes reach the player at once.
    assert!(set(&mut s, w, "bar_color", Val::Long(1)));
    assert!(!set(&mut s, w, "bar_color", Val::Long(9)));
    assert!(set(&mut s, w, "bar_flags", Val::Long(1 | 4)));
    let ops = bars(&mut s);
    assert!(ops.contains(&BossEventOp::UpdateStyle {
        color: 1,
        overlay: 0
    }));
    assert!(ops.contains(&BossEventOp::UpdateProperties(5)));
    assert!(set(&mut s, w, "bar_visible", Val::Long(0)));
    assert!(bars(&mut s).contains(&BossEventOp::Remove));
    assert!(set(&mut s, w, "bar_visible", Val::Long(1)));
    assert!(
        bars(&mut s)
            .iter()
            .any(|o| matches!(o, BossEventOp::Add { color: 1, .. }))
    );
    // A custom name renames the bar.
    let named = magnetite_text::Component::text("Boss");
    s.game.entities.get_mut(w).expect("wither").meta.set(
        magnetite_data::entity_data::entity::DATA_CUSTOM_NAME.index,
        magnetite_protocol::types::MetaValue::OptionalComponent(Some(named.clone())),
    );
    s.tick();
    assert!(bars(&mut s).contains(&BossEventOp::UpdateName(named)));
    // A player a plugin takes off loses the bar.
    assert!(set(&mut s, w, "bar_remove", Val::Long(i64::from(pid))));
    assert!(bars(&mut s).contains(&BossEventOp::Remove));
    assert!(set(&mut s, w, "bar_add", Val::Long(i64::from(pid))));
    assert!(!bars(&mut s).is_empty());
    s.game.remove_entity(w, magnetite_entity::Gone::Discard);
    s.tick();
    assert!(bars(&mut s).contains(&BossEventOp::Remove));
    let cow = spawn(&mut s, "cow", 2.5, y);
    assert_eq!(get(&mut s, cow, "bar_color"), None);
}

#[test]
fn withers_fire_skulls_and_drowned_throw_tridents_for_plugins() {
    let (mut s, _, y) = world("figure-ranged");
    let w = spawn(&mut s, "wither", 2.5, y);
    let d = spawn(&mut s, "drowned", 6.5, y);
    let pig = spawn(&mut s, "pig", 12.5, y);
    let skulls = count(&s, "minecraft:wither_skull");
    assert_eq!(
        super::super::act::act(
            &mut s.game,
            w,
            "ranged_attack",
            &Val::Text(format!("{pig},1.0"))
        ),
        Some(Val::None)
    );
    assert_eq!(count(&s, "minecraft:wither_skull"), skulls + 1);
    // The center head fires from three blocks up.
    let skull = s
        .game
        .entities
        .ids()
        .into_iter()
        .find(|&i| {
            s.game
                .ent(i)
                .is_some_and(|e| e.kind.name == "minecraft:wither_skull")
        })
        .expect("skull");
    let e = s.game.ent(skull).expect("skull");
    assert!((e.pos.y - (y + 3.0)).abs() < 0.01, "{}", e.pos.y);
    assert_eq!(e.thing().and_then(|t| t.owner), Some(w));
    assert!(e.vel.x > 0.0, "toward the pig");
    let tridents = count(&s, "minecraft:trident");
    assert_eq!(
        super::super::act::act(
            &mut s.game,
            d,
            "ranged_attack",
            &Val::Text(format!("{pig},1.0"))
        ),
        Some(Val::None)
    );
    assert_eq!(count(&s, "minecraft:trident"), tridents + 1);
    let t = s
        .game
        .entities
        .ids()
        .into_iter()
        .find(|&i| {
            s.game
                .ent(i)
                .is_some_and(|e| e.kind.name == "minecraft:trident")
        })
        .expect("trident");
    let e = s.game.ent(t).expect("trident");
    assert_eq!(e.thing().and_then(|t| t.owner), Some(d));
    assert!(e.vel.x > 0.5, "thrown hard toward the pig, {:?}", e.vel);
}

#[test]
fn stands_fall_and_slimes_wander_unless_plugins_stop_them() {
    let (mut s, _, y) = world("figure-paper-switches");
    s.game.run_command(None, "gamemode creative p0");
    let free = spawn(&mut s, "armor_stand", 2.5, y + 5.0);
    let held = spawn(&mut s, "armor_stand", 4.5, y + 5.0);
    assert!(set(&mut s, held, "can_tick", Val::Long(0)));
    let slime = spawn(&mut s, "slime", 8.5, y);
    assert!(set(&mut s, slime, "can_wander", Val::Long(0)));
    let start = s.game.ent(slime).expect("slime").pos;
    let mut highest = start.y;
    for _ in 0..80 {
        s.tick();
        highest = highest.max(s.game.ent(slime).expect("slime").pos.y);
    }
    let fy = s.game.ent(free).expect("stand").pos.y;
    assert!((fy - y).abs() < 0.01, "the ticking stand fell to {fy}");
    let hy = s.game.ent(held).expect("stand").pos.y;
    assert!(
        (hy - (y + 5.0)).abs() < 1.0e-9,
        "the stopped stand stayed at {hy}"
    );
    // A slime that may not wander never hops nor turns to walk.
    let now = s.game.ent(slime).expect("slime").pos;
    assert!(highest - start.y < 1.0e-6, "the slime hopped to {highest}");
    assert!((now.x - start.x).abs() < 1.0e-6 && (now.z - start.z).abs() < 1.0e-6);
    let goals = s
        .game
        .entities
        .get_mut(slime)
        .and_then(|e| e.mob())
        .expect("slime")
        .goal_infos();
    assert!(
        goals
            .iter()
            .filter(|g| matches!(g.key, "cube_mob_float" | "cube_mob_keep_on_jumping"))
            .all(|g| !g.running)
    );
    // Allowed again.
    assert!(set(&mut s, slime, "can_wander", Val::Long(1)));
    let mut hopped = false;
    for _ in 0..100 {
        s.tick();
        hopped |= s.game.ent(slime).expect("slime").pos.y > start.y + 0.1;
    }
    assert!(hopped, "the slime wanders again");
}

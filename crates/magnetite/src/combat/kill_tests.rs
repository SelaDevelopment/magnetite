// In process checks of who takes the credit for a death and what death messages say.

use super::tests::{name_of, player, ready, world};
use crate::game::test_server::TestServer;
use crate::stats::Kind;
use magnetite_command::score::{Objective, RenderType};
use magnetite_entity::enchant_fx::enchanted_stack;
use magnetite_entity::{DamageSource, Vec3};
use magnetite_inventory::stack::set_component;
use magnetite_protocol::packets::play::SystemChat;
use magnetite_protocol::types::ComponentValue;
use magnetite_protocol::{Decode, Packet};
use magnetite_text::{Component, Content, HoverEvent};

fn objective(s: &mut TestServer, criteria: &str) {
    s.game.world.cmd.scoreboard.add_objective(Objective {
        name: criteria.to_owned(),
        criteria: criteria.to_owned(),
        display_name: Component::text(criteria),
        render: RenderType::Integer,
        auto_update: false,
        format: None,
    });
}

fn score(s: &TestServer, holder: &str, criteria: &str) -> Option<i32> {
    let board = &s.game.world.cmd.scoreboard;
    board.get(holder, criteria).map(|v| v.value)
}

fn custom(s: &mut TestServer, id: i32, name: &str) -> i32 {
    let value = crate::stats::value_id(Kind::Custom, name).expect("stat");
    let p = player(s, id).player().expect("player");
    p.stats.get(Kind::Custom, value)
}

fn of_type(s: &mut TestServer, id: i32, kind: Kind, name: &str) -> i32 {
    let value = crate::stats::value_id(kind, name).expect("entity type");
    player(s, id)
        .player()
        .expect("player")
        .stats
        .get(kind, value)
}

// The last death message a client got.
fn last_death(s: &mut TestServer, index: usize) -> Option<(String, Vec<Component>)> {
    s.packets(index).into_iter().rev().find_map(|p| {
        let mut r = p.as_slice();
        let id = magnetite_protocol::read_varint(&mut r).ok()?;
        (id == SystemChat::ID).then_some(())?;
        let Content::Translate { key, args, .. } = SystemChat::decode(&mut r).ok()?.message.content
        else {
            return None;
        };
        key.starts_with("death.").then_some((key, args))
    })
}

#[test]
fn a_player_death_names_the_killer_its_team_and_its_weapon() {
    let (mut s, ids, y) = world("death-message", 2);
    let (a, b) = (ids[0], ids[1]);
    let (killer, victim) = (name_of(&mut s, a), name_of(&mut s, b));
    for c in [
        "deathCount",
        "playerKillCount",
        "totalKillCount",
        "killedByTeam.blue",
        "minecraft.custom:minecraft.deaths",
    ] {
        objective(&mut s, c);
    }
    let board = &mut s.game.world.cmd.scoreboard;
    board.add_team("hunters");
    board.modify_team("hunters", |t| {
        t.color = Some(9);
        t.prefix = Component::text("[H] ");
    });
    board.join_team(&killer, "hunters");
    // One tick tells the players what objectives follow and how their team looks.
    s.tick();
    let mut sword = enchanted_stack("diamond_sword", &[]);
    let name = ComponentValue::Text(Component::text("Justice"));
    set_component(&mut sword, "custom_name", name);
    ready(&mut s, a, Vec3::new(0.5, y, 0.5), sword);
    s.drain();
    let blow = DamageSource::player_attack(a, Vec3::ZERO);
    s.game
        .apply_effects(vec![magnetite_entity::Effect::HurtPlayer {
            id: b,
            src: blow,
            amount: 500.0,
        }]);
    let (key, args) = last_death(&mut s, 1).expect("death message");
    assert_eq!(key, "death.attack.player.item");
    assert_eq!(args[0].plain_text(), victim);
    assert_eq!(args[1].plain_text(), format!("[H] {killer}"));
    assert_eq!(args[1].style.insertion.as_deref(), Some(killer.as_str()));
    assert_eq!(args[2].plain_text(), "[Justice]");
    assert!(matches!(
        args[2].style.hover.as_deref(),
        Some(HoverEvent::Other(_))
    ));
    assert_eq!(custom(&mut s, a, "minecraft:player_kills"), 1);
    assert_eq!(of_type(&mut s, b, Kind::KilledBy, "minecraft:player"), 1);
    s.tick();
    assert_eq!(score(&s, &victim, "deathCount"), Some(1));
    assert_eq!(score(&s, &killer, "playerKillCount"), Some(1));
    assert_eq!(score(&s, &killer, "totalKillCount"), Some(1));
    assert_eq!(score(&s, &victim, "killedByTeam.blue"), Some(1));
    let deaths = "minecraft.custom:minecraft.deaths";
    assert_eq!(score(&s, &victim, deaths), Some(1));
}

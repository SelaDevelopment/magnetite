// In process checks of who takes the credit for a death and what death messages say.

use super::tests::{mob, name_of, pet, player, ready, world};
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

// An arrow hit by someone.
fn shot(by: i32, player: bool) -> DamageSource {
    let mut src = DamageSource::named("arrow").caused_by(by, Vec3::ZERO, player);
    src.direct = Some(-5);
    src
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
fn a_kill_by_an_arrow_counts_like_one_by_hand() {
    let (mut s, ids, y) = world("arrow-kill", 1);
    let pid = ids[0];
    let name = name_of(&mut s, pid);
    let zombie = mob(&mut s, "minecraft:zombie", Vec3::new(3.5, y, 0.5));
    let holder = s
        .game
        .entities
        .get(zombie)
        .expect("zombie")
        .uuid
        .to_string();
    for c in ["totalKillCount", "playerKillCount", "teamkill.red"] {
        objective(&mut s, c);
    }
    let board = &mut s.game.world.cmd.scoreboard;
    board.add_team("foes");
    board.modify_team("foes", |t| t.color = Some(12));
    board.join_team(&holder, "foes");
    assert!(s.game.hurt_entity_hit(zombie, shot(pid, true), 500.0));
    assert_eq!(custom(&mut s, pid, "minecraft:mob_kills"), 1);
    assert_eq!(of_type(&mut s, pid, Kind::Killed, "minecraft:zombie"), 1);
    assert_eq!(
        player(&mut s, pid)
            .player()
            .expect("player")
            .stats
            .kills
            .len(),
        1
    );
    assert_eq!(score(&s, &name, "totalKillCount"), Some(1));
    assert_eq!(score(&s, &name, "playerKillCount"), None);
    assert_eq!(score(&s, &name, "teamkill.red"), Some(1));
}

#[test]
fn what_a_victim_shrugs_off_counts_for_the_attacker() {
    let (mut s, ids, y) = world("dealt-less", 2);
    let (pid, other) = (ids[0], ids[1]);
    let zombie = mob(&mut s, "minecraft:zombie", Vec3::new(3.5, y, 0.5));
    for effect in ["resistance", "absorption"] {
        let give = format!("effect give @e[type=zombie] {effect} 100 0");
        s.game.run_console_capture(&give);
    }
    assert!(s.game.hurt_entity_hit(zombie, shot(pid, true), 5.0));
    assert_eq!(custom(&mut s, pid, "minecraft:damage_dealt_resisted"), 10);
    let soaked = custom(&mut s, pid, "minecraft:damage_dealt_absorbed");
    assert!((30..=40).contains(&soaked), "{soaked}");
    // A player counts what it resists itself.
    s.game
        .run_console_capture("effect give @a resistance 100 0");
    let hit = magnetite_entity::Effect::HurtPlayer {
        id: other,
        src: shot(pid, true),
        amount: 5.0,
    };
    s.game.apply_effects(vec![hit]);
    assert_eq!(custom(&mut s, pid, "minecraft:damage_dealt_resisted"), 10);
    assert_eq!(custom(&mut s, other, "minecraft:damage_resisted"), 10);
}

#[test]
fn a_finishing_blow_by_something_else_credits_the_last_player() {
    let (mut s, ids, y) = world("assist-kill", 1);
    let pid = ids[0];
    let zombie = mob(&mut s, "minecraft:zombie", Vec3::new(3.5, y, 0.5));
    assert!(s.game.hurt_entity_hit(zombie, shot(pid, true), 2.0));
    let mut fall = DamageSource::named("fall");
    fall.bypasses_cooldown = true;
    assert!(s.game.hurt_entity_hit(zombie, fall, 500.0));
    assert_eq!(custom(&mut s, pid, "minecraft:mob_kills"), 1);
    // The type only counts for the entity behind the last blow.
    assert_eq!(of_type(&mut s, pid, Kind::Killed, "minecraft:zombie"), 0);
}

#[test]
fn a_tame_wolf_kills_for_its_owner() {
    let (mut s, ids, y) = world("wolf-kill", 1);
    let pid = ids[0];
    let wolf = pet(&mut s, pid, Vec3::new(2.5, y, 0.5));
    let sheep = mob(&mut s, "minecraft:sheep", Vec3::new(3.5, y, 0.5));
    let bite = DamageSource::named("mob_attack").caused_by(wolf, Vec3::ZERO, false);
    assert!(s.game.hurt_entity_hit(sheep, bite, 500.0));
    assert_eq!(custom(&mut s, pid, "minecraft:mob_kills"), 1);
    assert_eq!(of_type(&mut s, pid, Kind::Killed, "minecraft:sheep"), 0);
    assert_eq!(
        s.game.entities.get(sheep).expect("sheep").killer(),
        Some(pid)
    );
    // A wild wolf hunts for itself.
    let wild = mob(&mut s, "minecraft:wolf", Vec3::new(2.5, y, 2.5));
    let prey = mob(&mut s, "minecraft:sheep", Vec3::new(3.5, y, 2.5));
    let bite = DamageSource::named("mob_attack").caused_by(wild, Vec3::ZERO, false);
    assert!(s.game.hurt_entity_hit(prey, bite, 500.0));
    assert_eq!(custom(&mut s, pid, "minecraft:mob_kills"), 1);
}

#[test]
fn a_wither_leaves_a_rose() {
    let (mut s, _, y) = world("wither-rose", 1);
    let wither = mob(&mut s, "minecraft:wither", Vec3::new(8.5, y + 6.0, 0.5));
    let skull = DamageSource::named("wither_skull").caused_by(wither, Vec3::ZERO, false);
    let at = [3, y as i32, 0];
    let dirt = magnetite_block::state::default_of("minecraft:dirt");
    s.game.set_block_with_light([at[0], at[1] - 1, at[2]], dirt);
    let cow = mob(&mut s, "minecraft:cow", Vec3::new(3.5, y, 0.5));
    assert!(s.game.hurt_entity_hit(cow, skull, 500.0));
    let rose = magnetite_block::state::default_of("minecraft:wither_rose");
    assert_eq!(s.game.bs(at), rose);
    // Where no rose can grow it drops.
    let roses = |s: &TestServer| {
        let ids = s.game.entities.ids();
        ids.iter()
            .filter_map(|id| s.game.ent(*id))
            .filter(|e| match &e.body {
                magnetite_entity::Body::Item(i) => {
                    magnetite_data::registries::ITEM.name(i.stack.item as u32)
                        == Some("minecraft:wither_rose")
                }
                _ => false,
            })
            .count()
    };
    assert_eq!(roses(&s), 0);
    let cow = mob(&mut s, "minecraft:cow", Vec3::new(3.5, y, 0.5));
    assert!(s.game.hurt_entity_hit(cow, skull, 500.0));
    assert_eq!(roses(&s), 1);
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

#[test]
fn teams_hide_death_messages() {
    let (mut s, ids, _) = world("hidden-death", 3);
    let names: Vec<String> = ids.iter().map(|&id| name_of(&mut s, id)).collect();
    let board = &mut s.game.world.cmd.scoreboard;
    board.add_team("quiet");
    // The message only goes to the own team.
    board.modify_team("quiet", |t| t.death_messages = 2);
    for n in &names[..2] {
        board.join_team(n, "quiet");
    }
    s.drain();
    assert!(crate::survival::command::kill_player(&mut s.game, ids[0]));
    assert!(last_death(&mut s, 1).is_some());
    assert!(last_death(&mut s, 2).is_none());
}

#[test]
fn objectives_mirror_the_values_of_players() {
    let (mut s, ids, _) = world("mirror-score", 1);
    let pid = ids[0];
    let name = name_of(&mut s, pid);
    for c in ["health", "food", "level", "xp", "air", "armor"] {
        objective(&mut s, c);
    }
    s.tick();
    s.tick();
    // A new objective waits for a change.
    assert_eq!(score(&s, &name, "food"), None);
    let st = crate::survival::state(player(&mut s, pid)).expect("state");
    (st.health, st.food, st.xp_level, st.xp_total) = (7.5, 11, 3, 40);
    s.tick();
    s.tick();
    assert_eq!(score(&s, &name, "health"), Some(8));
    assert_eq!(score(&s, &name, "food"), Some(11));
    assert_eq!(score(&s, &name, "level"), Some(3));
    assert_eq!(score(&s, &name, "xp"), Some(40));
    assert_eq!(score(&s, &name, "air"), None);
}

#[test]
fn a_data_pack_table_adds_to_what_a_dead_player_drops() {
    let (mut s, ids, y) = world("player-table", 2);
    let (a, b) = (ids[0], ids[1]);
    let table = serde_json::json!({"pools": [{"rolls": 1, "entries": [
        {"type": "minecraft:item", "name": "minecraft:player_head"}
    ], "conditions": [
        {"condition": "minecraft:killed_by_player"},
        {"condition": "minecraft:entity_properties", "entity": "attacker", "predicate": {
            "equipment": {"mainhand": {"items": "minecraft:diamond_sword"}}
        }}
    ]}]});
    let sword = enchanted_stack("diamond_sword", &[]);
    ready(&mut s, a, Vec3::new(0.5, y, 0.5), sword);
    let head = magnetite_data::registries::ITEM.id("minecraft:player_head");
    let mut found = 0;
    // Another test server may load its own tables meanwhile.
    for _ in 0..20 {
        let tables = [("minecraft:entities/player".to_string(), table.clone())];
        magnetite_entity::set_pack_loot_tables(tables.into());
        s.game
            .apply_effects(vec![magnetite_entity::Effect::HurtPlayer {
                id: b,
                src: shot(a, true),
                amount: 500.0,
            }]);
        found = s
            .game
            .entities
            .ids()
            .into_iter()
            .filter_map(|id| s.game.ent(id))
            .filter(|e| match &e.body {
                magnetite_entity::Body::Item(i) => Some(i.stack.item as u32) == head,
                _ => false,
            })
            .count();
        if found > 0 {
            break;
        }
        crate::survival::respawn_player(&mut s.game, b);
    }
    assert_eq!(found, 1);
}

#[test]
fn a_blast_names_the_mob_behind_it() {
    for (name, expected) in [
        ("blast-creeper", "death.attack.explosion.player"),
        ("blast-nobody", "death.attack.explosion"),
    ] {
        let (mut s, ids, y) = world(name, 1);
        let creeper = mob(&mut s, "minecraft:creeper", Vec3::new(1.5, y, 0.5));
        let source = (name == "blast-creeper").then_some(creeper);
        s.drain();
        player(&mut s, ids[0]).pos = Vec3::new(0.5, y, 0.5);
        s.game.explode(magnetite_entity::Explosion {
            pos: Vec3::new(1.5, y, 0.5),
            power: 20.0,
            fire: false,
            breaks_blocks: false,
            source,
            direct: None,
            by_player: false,
            damage_kind: DamageSource::kind_of("minecraft:explosion"),
            interaction: magnetite_entity::ExplosionInteraction::None,
            block: None,
        });
        let (key, _) = last_death(&mut s, 0).expect("death message");
        assert_eq!(key, expected);
    }
}

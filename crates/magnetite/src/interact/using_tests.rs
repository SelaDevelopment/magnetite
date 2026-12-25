// In process checks of horns and food.

use crate::game::test_server::TestServer;
use crate::menu_asks::tests::run;
use magnetite_block::Level;
use magnetite_block::items::stack::{self};
use magnetite_entity::Effect;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_nbt::Tag;
use magnetite_protocol::packets::play::Sound;
use magnetite_protocol::types::Holder;
use magnetite_protocol::{Decode, Packet};

// Two players next to each other with an item in the hand of the first.
fn world(name: &str, item: &str) -> (TestServer, i32) {
    let mut s = TestServer::new(&format!("using-{name}"));
    s.join(0, 2, false);
    for _ in 0..3 {
        s.tick();
    }
    let ids: Vec<i32> = s.game.views.keys().copied().collect();
    for &id in &ids {
        let e = s.game.entities.get_mut(id).expect("player");
        if let Some(p) = e.player_mut() {
            p.awaiting_teleport = None;
        }
    }
    s.game.run_console_capture("gamemode survival @a");
    s.game.run_console_capture(&format!(
        "item replace entity @a weapon.mainhand with minecraft:{item}"
    ));
    s.tick();
    s.drain();
    let uuid = magnetite_net::offline_uuid("p0");
    let mut users = ids.into_iter();
    let first = users.find(|&id| s.game.entities.get(id).is_some_and(|e| e.uuid == uuid));
    (s, first.expect("the first player"))
}

// Names of the sounds a client got with their volume and source.
fn sounds(s: &mut TestServer, index: usize) -> Vec<(String, f32, i32)> {
    s.packets(index)
        .into_iter()
        .filter_map(|p| {
            let mut r = p.as_slice();
            let id = magnetite_protocol::read_varint(&mut r).ok()?;
            (id == Sound::ID).then_some(())?;
            let p = Sound::decode(&mut r).ok()?;
            let Holder::Reference(id) = p.sound else {
                return None;
            };
            let name = magnetite_data::registries::SOUND_EVENT.name(id as u32)?;
            Some((
                name.trim_start_matches("minecraft:").to_owned(),
                p.volume,
                p.source,
            ))
        })
        .collect()
}

#[test]
fn plugins_may_dress_a_mob_without_a_sound() {
    use crate::host_mobs::{MobWrite, Put};
    const HEAD: usize = 5;
    let (mut s, id) = world("dress", "stick");
    let at = s.game.ent(id).expect("a player").pos.to_array();
    // The sun would wear the helmet of a zombie.
    let cow = s.game.summon("minecraft:husk", at).expect("a husk");
    s.tick();
    s.tick();
    s.drain();
    for (put, helmet, heard) in [
        (Put::Silent, "minecraft:golden_helmet", false),
        (Put::Heard, "minecraft:iron_helmet", true),
        (Put::Heard, "minecraft:iron_helmet", false),
    ] {
        let stack = magnetite_inventory::stack::make(helmet, 1);
        s.game
            .apply_mob_write(cow, MobWrite::Equip(HEAD, stack, put));
        s.tick();
        let equip = |h: &(String, f32, i32)| h.0.starts_with("item.armor.equip");
        assert_eq!(sounds(&mut s, 0).iter().any(equip), heard, "{helmet}");
    }
}

#[test]
fn plugins_hear_of_the_item_a_brush_finds() {
    let (mut s, id) = world("brush-find", "brush");
    let p = s.game.entities.get(id).expect("player").pos;
    let at = [
        p.x.floor() as i32,
        p.y.floor() as i32 - 1,
        p.z.floor() as i32,
    ];
    let sand = magnetite_data::blocks::default_state("minecraft:suspicious_sand").expect("sand");
    let mut find = |cancel: bool| {
        s.game
            .with_level(|l| magnetite_block::set_block(l, at, sand, 3));
        s.game.with_level(|l| {
            let mut be = magnetite_world::BlockEntity::new("minecraft:brushable_block");
            let gem = magnetite_entity::item_to_nbt(&stack::stack_of("minecraft:emerald", 1));
            be.data.insert("item".into(), Tag::Compound(gem));
            be.data.insert("brush_count".into(), Tag::Long(9));
            l.set_block_entity(at, be);
        });
        let (fired, out) = run(&mut s, id, &|| (), &|ctx| {
            ctx.player.pitch = 90.0;
            let m = super::me(ctx.player).expect("facts");
            let held = stack::stack_of("minecraft:brush", 1);
            super::start_brush(ctx, &m, 0, held.clone());
            let using = ctx.player.player().and_then(|p| p.actions.using.clone());
            // The found item gets the next id.
            let last = ctx.shared.entities.reserve_id();
            let gem = stack::stack_of("minecraft:emerald", 2);
            if cancel {
                fake::answer(ids::BLOCK_DROPS, vec![CANCELLED]);
            } else {
                fake::answer_with(ids::BLOCK_DROPS, 0, |p| {
                    p.int(1).int(last + 1).item(&gem);
                });
            }
            super::brush_tick(ctx, &m, &using.expect("brushing"), 4, held);
            super::stop(ctx.player, &mut ctx.out.effects);
        });
        let told = fired.iter().filter(|f| f.0 == ids::BLOCK_DROPS).count();
        let born: Vec<_> = out
            .effects
            .iter()
            .filter_map(|f| match f {
                Effect::Spawn(e) => e.item(),
                _ => None,
            })
            .map(|i| (stack::item_name(i.stack.item), i.stack.count))
            .collect();
        (told, born)
    };
    assert_eq!(find(false), (1, vec![("minecraft:emerald", 2)]));
    assert_eq!(find(true), (1, vec![]));
}

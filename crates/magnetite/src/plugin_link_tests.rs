// In process checks of the profile host call, simulation distance and merchant trades.

use crate::game::test_server::TestServer;
use crate::plugin_profile::sub;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::{
    self, AddEntity, BlockEntityData, OpenScreen, PlayerInfoRemove, RemoveEntities, Respawn,
    SetSimulationDistance,
};
use magnetite_protocol::types::{ComponentValue, HashedStack, Property};
use magnetite_protocol::{Decode, Encode, Packet};
use magnetite_world::ChunkPos;

fn sent<P: Packet + Decode>(s: &mut TestServer, i: usize) -> Vec<P> {
    s.packets(i)
        .iter()
        .filter_map(|p| {
            let mut r = p.as_slice();
            let id = magnetite_protocol::read_varint(&mut r).ok()?;
            (id == P::ID).then_some(())?;
            P::decode(&mut r).ok()
        })
        .collect()
}

// Raw packets of one type.
fn raw(s: &mut TestServer, i: usize, id: i32) -> Vec<Vec<u8>> {
    s.packets(i)
        .iter()
        .filter_map(|p| {
            let mut r = p.as_slice();
            (magnetite_protocol::read_varint(&mut r).ok()? == id).then(|| r.to_vec())
        })
        .collect()
}

fn link_call(s: &TestServer, id: i32, op: i32, body: impl FnOnce(&mut WireWriter)) -> Vec<u8> {
    let mut w = WireWriter::new();
    w.int(id).int(op);
    body(&mut w);
    let bytes = w.finish();
    let mut out = WireWriter::new();
    s.game
        .host
        .plugin_link(&mut WireReader::new(&bytes), &mut out)
        .expect("profile call");
    out.finish()
}

// Queues a menu op of a plugin for the next player stage.
fn queue(s: &mut TestServer, id: i32, op: i32, data: Vec<u8>) {
    let p = s.game.entities.get_mut(id).and_then(|e| e.player_mut());
    p.expect("player").menus.queue_plugin(op, data);
}

// Runs a server call as plugin code in the main window.
fn server_call(s: &TestServer, body: impl FnOnce(&mut WireWriter)) -> Vec<u8> {
    let host = s.game.host.clone();
    let mut w = WireWriter::new();
    body(&mut w);
    let bytes = w.finish();
    let mut out = WireWriter::new();
    crate::world_access::bind(&s.game);
    let r = host.plugin_server(&mut WireReader::new(&bytes), &mut out);
    crate::world_access::unbind();
    r.expect("server call");
    out.finish()
}

fn ids(s: &TestServer) -> Vec<i32> {
    let mut v: Vec<i32> = s.game.views.keys().copied().collect();
    v.sort_unstable();
    v
}

#[test]
fn a_plugin_profile_reaches_every_client_and_later_reads() {
    let mut s = TestServer::new("link-profile");
    s.join(0, 2, true);
    for _ in 0..40 {
        s.tick();
    }
    let by_name = |s: &TestServer, n: &str| {
        s.game
            .views
            .iter()
            .find(|(_, v)| v.link.profile.name == n)
            .map(|(&id, _)| id)
            .expect("joined")
    };
    let (me, other) = (by_name(&s, "p0"), by_name(&s, "p1"));
    assert!(
        s.game.views[&other].tracks(me),
        "the other player tracks it"
    );
    s.drain();
    let uuid = s.game.views[&me].link.uuid();
    link_call(&s, me, sub::PROFILE_SET, |w| {
        w.int(1).str("textures").str("fresh").int(1).str("signed");
    });
    // Reads see the new properties at once.
    let back = link_call(&s, me, sub::PROFILE_GET, |_| {});
    let mut r = WireReader::new(&back);
    assert_eq!(r.str(), Some("p0"));
    let (hi, lo) = (r.long().unwrap() as u64, r.long().unwrap() as u64);
    assert_eq!(uuid::Uuid::from_u64_pair(hi, lo), uuid);
    assert_eq!(r.int(), Some(1));
    assert_eq!(r.str(), Some("textures"));
    assert_eq!(r.str(), Some("fresh"));
    assert_eq!(r.int(), Some(1));
    assert_eq!(r.str(), Some("signed"));
    s.game.apply_player_ops();
    // The other client drops the entry and the entity.
    let other_packets = s.packets(1);
    let kinds: Vec<i32> = other_packets
        .iter()
        .filter_map(|p| magnetite_protocol::read_varint(&mut p.as_slice()).ok())
        .collect();
    let at = |id: i32| kinds.iter().position(|&k| k == id);
    let remove = at(PlayerInfoRemove::ID).expect("entry removed");
    let add = at(play::PlayerInfoUpdate::ID).expect("entry added");
    let gone = at(RemoveEntities::ID).expect("entity removed");
    assert!(remove < add && add < gone, "{kinds:?}");
    let update = other_packets
        .iter()
        .find(|p| {
            magnetite_protocol::read_varint(&mut p.as_slice()).ok()
                == Some(play::PlayerInfoUpdate::ID)
        })
        .expect("update");
    let text = String::from_utf8_lossy(update);
    assert!(text.contains("fresh") && text.contains("signed"));
    // The player itself respawns into the same world keeping all data.
    let respawn = sent::<Respawn>(&mut s, 0);
    assert_eq!(respawn.len(), 1);
    assert_eq!(respawn[0].data_to_keep, 3);
    // The tracker spawns the player again in the next publish.
    s.tick();
    assert!(
        sent::<AddEntity>(&mut s, 1).iter().any(|a| a.id == me),
        "the entity came back"
    );
    // The tab list cache gives later joins the new properties.
    let entry = s.game.info_entry(me, &s.game.views[&me].link.clone());
    assert_eq!(
        entry.properties,
        vec![Property {
            name: "textures".into(),
            value: "fresh".into(),
            signature: Some("signed".into()),
        }]
    );
    // Without a PROXY header there is no proxy address.
    let proxy = link_call(&s, me, sub::HAPROXY, |_| {});
    assert_eq!(WireReader::new(&proxy).int(), Some(0));
}

#[test]
fn a_client_gets_back_what_a_respawn_packet_took() {
    use crate::plugin_player::act::RESEND;
    let mut s = TestServer::new("link-resend");
    s.join(0, 1, false);
    for _ in 0..5 {
        s.tick();
    }
    let id = ids(&s)[0];
    let mut after = |what: i64| -> Vec<i32> {
        s.drain();
        s.game.apply_player_action(id, RESEND, &[what], &[]);
        s.tick();
        s.packets(0)
            .iter()
            .filter_map(|p| magnetite_protocol::read_varint(&mut p.as_slice()).ok())
            .collect()
    };
    let (health, slot) = (play::SetHealth::ID, play::SetHeldSlot::ID);
    let own = after(0);
    assert!(own.contains(&health) && !own.contains(&slot), "{own:?}");
    let items = after(1);
    assert!(items.contains(&health) && items.contains(&slot));
    let world = after(2);
    assert!(world.contains(&play::InitializeBorder::ID) && !world.contains(&health));
    let abilities = after(3);
    assert!(abilities.contains(&play::PlayerAbilities::ID) && !abilities.contains(&health));
}

// The selected slot as the game and as plugins see it.
fn selected(s: &mut TestServer, id: i32) -> (usize, i64) {
    let p = s.game.entities.get(id).and_then(|e| e.player());
    let p = p.expect("player");
    let told = p.host.record()[crate::host::field::HELD_SLOT];
    (p.inventory.selected, told)
}

#[test]
fn the_saved_hotbar_slot_reaches_plugins_and_the_client() {
    let slots = |s: &mut TestServer, i: usize| -> Vec<i32> {
        let sent = sent::<play::SetHeldSlot>(s, i);
        sent.iter().map(|p| p.slot).collect()
    };
    let mut s = TestServer::new("link-held");
    s.join(0, 1, false);
    s.tick();
    let id = ids(&s)[0];
    assert_eq!(selected(&mut s, id), (0, 0));
    assert_eq!(slots(&mut s, 0), [0]);
    let p = s.game.entities.get_mut(id).and_then(|e| e.player_mut());
    p.expect("player").inventory.selected = 5;
    s.game.quit(id);
    s.game.store.flush();
    s.join(0, 1, false);
    s.tick();
    let id = ids(&s)[0];
    assert_eq!(selected(&mut s, id), (5, 5));
    assert_eq!(slots(&mut s, 1), [5]);
    // A plugin that loads the saved data again gets the saved slot back.
    let p = s.game.entities.get_mut(id).and_then(|e| e.player_mut());
    let p = p.expect("player");
    p.inventory.selected = 2;
    p.host.held.store(2, std::sync::atomic::Ordering::Relaxed);
    let load = crate::plugin_player::act::LOAD;
    s.game.apply_player_action(id, load, &[], &[]);
    assert_eq!(selected(&mut s, id), (5, 5));
    assert_eq!(slots(&mut s, 1), [5]);
}

#[test]
fn a_client_keeps_its_hotbar_slot_in_another_world() {
    let mut s = TestServer::new("link-held-world");
    s.join(0, 1, false);
    s.tick();
    let id = ids(&s)[0];
    let p = s.game.entities.get_mut(id).and_then(|e| e.player_mut());
    let p = p.expect("player");
    p.inventory.selected = 5;
    p.host.held.store(5, std::sync::atomic::Ordering::Relaxed);
    s.drain();
    let line = "execute in the_nether run tp p0 8.5 200 8.5";
    s.game.run_command(None, line);
    s.tick();
    assert_eq!(s.game.dim_of(id), magnetite_data::dims::NETHER);
    // The respawn packet makes the client forget the slot.
    let (world, slot) = (Respawn::ID, play::SetHeldSlot::ID);
    let mut told = Vec::new();
    for p in s.packets(0) {
        let mut r = p.as_slice();
        match magnetite_protocol::read_varint(&mut r) {
            Ok(k) if k == world => told.push(None),
            Ok(k) if k == slot => {
                let held = play::SetHeldSlot::decode(&mut r).expect("a slot");
                told.push(Some(held.slot));
            }
            _ => {}
        }
    }
    assert_eq!(told, [None, Some(5)]);
}

#[test]
fn each_player_simulates_its_own_distance() {
    let mut s = TestServer::new("link-sim");
    s.join(0, 1, false);
    for _ in 0..5 {
        s.tick();
    }
    let id = ids(&s)[0];
    let at = |s: &TestServer| {
        let p = s.game.entities.published(id).expect("player").read();
        ChunkPos::new(p.chunk_x, p.chunk_z)
    };
    let center = at(&s);
    let dim = s.game.dims.active;
    let far = |s: &TestServer, d: i32| {
        s.game
            .simulated_in(dim)
            .is_some_and(|set| set.contains(&ChunkPos::new(center.x + d, center.z)))
    };
    s.drain();
    let mut w = WireWriter::new();
    w.int(id)
        .int(crate::plugin_player::sub::WRITE)
        .int(crate::plugin_player::rec::SIM_DISTANCE)
        .long(2);
    let bytes = w.finish();
    s.game
        .host
        .plugin_player(&mut WireReader::new(&bytes), &mut WireWriter::new())
        .expect("write");
    s.game.apply_player_ops();
    assert_eq!(
        sent::<SetSimulationDistance>(&mut s, 0)
            .last()
            .map(|p| p.distance),
        Some(2)
    );
    s.ingest();
    assert!(far(&s, 2) && !far(&s, 3), "two chunks simulate");
    let mut w = WireWriter::new();
    w.int(id)
        .int(crate::plugin_player::sub::WRITE)
        .int(crate::plugin_player::rec::SIM_DISTANCE)
        .long(7);
    let bytes = w.finish();
    s.game
        .host
        .plugin_player(&mut WireReader::new(&bytes), &mut WireWriter::new())
        .expect("write");
    s.game.apply_player_ops();
    s.ingest();
    assert!(far(&s, 7) && !far(&s, 8), "seven chunks simulate");
    // A respawn keeps the distance.
    let p = s
        .game
        .entities
        .get(id)
        .and_then(|e| e.player())
        .expect("player");
    assert_eq!(
        crate::plugin_player::respawned(&p.plugin).sim_distance,
        Some(7)
    );
    // A server wide change leaves the player its own distance.
    s.drain();
    s.game.set_simulation_distance(3);
    assert_eq!(
        sent::<SetSimulationDistance>(&mut s, 0)
            .last()
            .map(|p| p.distance),
        Some(7)
    );
}

#[test]
fn maps_in_item_frames_list_their_tracking_players() {
    let mut s = TestServer::new("link-frames");
    s.join(0, 1, false);
    for _ in 0..5 {
        s.tick();
    }
    let id = ids(&s)[0];
    let pos = s.game.entities.get(id).expect("player").pos;
    let block = [
        pos.x.floor() as i32 + 2,
        pos.y.floor() as i32,
        pos.z.floor() as i32,
    ];
    let mut frame = magnetite_entity::spawned::<crate::game::PlayerSim>(
        magnetite_entity::new_frame(0, false, block, 1, magnetite_entity::entity_rng()),
    );
    let mut map = magnetite_inventory::stack::make("minecraft:filled_map", 1);
    magnetite_inventory::stack::set_component(&mut map, "map_id", ComponentValue::VarInt(42));
    frame.set_frame_item(map, false, &mut Vec::new());
    let frame_id = s.game.add_entity(frame);
    for _ in 0..40 {
        s.tick();
    }
    let out = server_call(&s, |w| {
        w.int(crate::plugin_server::sub::MAP_FRAMES).int(1).int(42);
    });
    let mut r = WireReader::new(&out);
    assert_eq!(r.int(), Some(1));
    assert_eq!(r.int(), Some(frame_id));
    assert_eq!(r.int(), Some(42));
    assert_eq!(r.int(), Some(1));
    assert_eq!(r.int(), Some(id));
    // A map nobody renders lists no frame.
    let out = server_call(&s, |w| {
        w.int(crate::plugin_server::sub::MAP_FRAMES).int(1).int(7);
    });
    assert_eq!(WireReader::new(&out).int(), Some(0));
}

#[test]
fn the_marker_of_a_framed_map_leaves_with_the_frame() {
    let mut s = TestServer::new("link-unframe");
    s.join(0, 1, false);
    s.tick();
    let pos = s.game.entities.get(ids(&s)[0]).expect("player").pos;
    let block = [pos.x.floor() as i32, pos.y.floor() as i32, 0];
    let dim = "minecraft:overworld";
    let map = s.game.maps.lock().create(pos.x, 0.0, 0, true, true, dim);
    let id = crate::maps::map_id(&map).expect("a map id");
    let markers = |s: &TestServer| s.game.maps.lock().get(id).expect("a map").framed();
    for killed in [false, true] {
        let mut frame = magnetite_entity::spawned::<crate::game::PlayerSim>(
            magnetite_entity::new_frame(0, false, block, 1, magnetite_entity::entity_rng()),
        );
        frame.set_frame_item(map.clone(), false, &mut Vec::new());
        let frame = s.game.add_entity(frame);
        (0..20).for_each(|_| s.tick());
        assert_eq!(markers(&s), (1, 1));
        if killed {
            s.game.kill(frame);
        } else {
            let hit = magnetite_entity::DamageSource::named("cactus");
            s.game.hurt_entity_hit(frame, hit, 1.0);
        }
        assert_eq!(markers(&s), (0, 0));
    }
}

#[test]
fn menus_a_plugin_runs_use_its_window_and_keep_their_items() {
    for keeps in [true, false] {
        let mut s = TestServer::new(if keeps { "link-run-keep" } else { "link-run" });
        s.join(0, 1, false);
        for _ in 0..3 {
            s.tick();
        }
        let id = ids(&s)[0];
        let paper = magnetite_inventory::stack::make("minecraft:paper", 1);
        let mut w = WireWriter::new();
        w.int(120).int(i32::from(keeps));
        w.int(114).str(r#"{"text":"Ask"}"#).int(1);
        crate::plugin_events::item(&mut w, &paper);
        s.drain();
        queue(&mut s, id, crate::plugin_menus::op::RUN, w.finish());
        s.tick();
        let all = s.packets(0);
        let count = |id: i32| {
            let is = |p: &&std::sync::Arc<Vec<u8>>| {
                magnetite_protocol::read_varint(&mut p.as_slice()).ok() == Some(id)
            };
            all.iter().filter(is).count()
        };
        assert_eq!(
            count(OpenScreen::ID),
            0,
            "the plugin sends the screen itself"
        );
        assert!(count(play::ContainerSetContent::ID) > 0);
        let mut w = WireWriter::new();
        w.int(120);
        queue(&mut s, id, crate::plugin_menus::op::RESEND, w.finish());
        s.drain();
        s.tick();
        assert_eq!(raw(&mut s, 0, play::ContainerSetContent::ID).len(), 1);
        let link = s.game.views[&id].link.clone();
        let mut b = Vec::new();
        play::ContainerCloseIn { container_id: 120 }.encode(&mut b);
        link.inbound
            .push(play::Inbound::Other(play::ContainerCloseIn::ID, b));
        s.tick();
        let p = s.game.entities.get(id).and_then(|e| e.player());
        let slots = &p.expect("player").inventory.slots;
        let back = slots.iter().any(|i| i.item == paper.item && !i.is_empty());
        assert_eq!(back, !keeps, "the server returns only items it looks after");
    }
}

#[test]
fn data_of_a_player_names_the_held_item() {
    let mut s = TestServer::new("link-held");
    s.join(0, 1, false);
    s.tick();
    let id = ids(&s)[0];
    let held = |s: &TestServer| {
        s.game
            .command_nbt(id)
            .expect("data")
            .get("SelectedItem")
            .cloned()
    };
    assert_eq!(held(&s), None);
    let p = s.game.entities.get_mut(id).and_then(|e| e.player_mut());
    p.expect("player").inventory.slots[0] = magnetite_inventory::stack::make("minecraft:paper", 3);
    let Some(Tag::Compound(c)) = held(&s) else {
        panic!("no held item");
    };
    assert_eq!(c.get("id"), Some(&Tag::String("minecraft:paper".into())));
    assert_eq!(c.get("count"), Some(&Tag::Int(3)));
}

#[test]
fn plugin_merchant_trades_reach_the_trades_call() {
    let mut s = TestServer::new("link-merchant");
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    let id = ids(&s)[0];
    let emerald = magnetite_inventory::stack::make("minecraft:emerald", 5);
    let diamond = magnetite_inventory::stack::make("minecraft:diamond", 1);
    {
        let p = s
            .game
            .entities
            .get_mut(id)
            .and_then(|e| e.player_mut())
            .expect("player");
        p.inventory.slots[0] = emerald.clone();
        p.host.inventory.lock()[0] = emerald.clone();
        // A title, level, experience and one offer.
        let mut w = WireWriter::new();
        w.str(r#"{"text":"Shop"}"#).int(0).int(0).int(1);
        crate::plugin_events::item(&mut w, &magnetite_inventory::stack::with_count(&emerald, 1));
        crate::plugin_events::item(&mut w, &magnetite_protocol::types::ItemStack::empty());
        crate::plugin_events::item(&mut w, &diamond);
        w.int(0).int(3).int(0).int(0).int(0).long(0);
        p.menus.queue_plugin(4, w.finish());
    }
    s.tick();
    s.tick();
    let window = sent::<OpenScreen>(&mut s, 0)
        .last()
        .map(|o| o.container_id)
        .expect("the trading menu opened");
    let link = s.game.views[&id].link.clone();
    let mut b = Vec::new();
    play::SelectTrade { item: 0 }.encode(&mut b);
    link.inbound
        .push(play::Inbound::Other(play::SelectTrade::ID, b));
    s.tick();
    let mut b = Vec::new();
    play::ContainerClick {
        container_id: window,
        state_id: 0,
        slot: 2,
        button: 0,
        input: 0,
        changed_slots: Vec::new(),
        carried: HashedStack::Empty,
    }
    .encode(&mut b);
    link.inbound
        .push(play::Inbound::Other(play::ContainerClick::ID, b));
    s.tick();
    s.tick();
    let out = server_call(&s, |w| {
        w.int(crate::plugin_server::sub::MERCHANT_TRADES)
            .int(1)
            .int(id);
    });
    let mut r = WireReader::new(&out);
    assert_eq!(r.int(), Some(1));
    assert_eq!(r.int(), Some(id));
    assert_eq!(r.int(), Some(1), "the menu is still open");
    assert_eq!(r.int(), Some(1), "one trade");
    assert_eq!(r.int(), Some(0));
    assert_eq!(r.int(), Some(1), "the use counts");
    assert_eq!(r.int(), Some(-1));
    // A second call has nothing new.
    let out = server_call(&s, |w| {
        w.int(crate::plugin_server::sub::MERCHANT_TRADES)
            .int(1)
            .int(id);
    });
    let mut r = WireReader::new(&out);
    r.int();
    r.int();
    r.int();
    assert_eq!(r.int(), Some(0));
}

#[test]
fn a_block_update_sends_the_snapshot_update_tag() {
    let mut s = TestServer::new("link-block");
    s.join(0, 1, false);
    s.ingest();
    let id = ids(&s)[0];
    s.drain();
    let mut data = Compound::new();
    let mut front = Compound::new();
    front.insert(
        "messages".into(),
        Tag::List(vec![Tag::String("\"Hi\"".into()); 4]),
    );
    data.insert("front_text".into(), Tag::Compound(front));
    data.insert("PublicBukkitValues".into(), Tag::Compound(Compound::new()));
    let mut bytes = Vec::new();
    magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(data)));
    let mut w = WireWriter::new();
    w.int(id)
        .int(crate::plugin_client::sub::BLOCK_ENTITY)
        .int(1)
        .int(64)
        .int(2)
        .str("minecraft:sign")
        .bytes(&bytes)
        .int(0);
    let req = w.finish();
    s.game
        .host
        .plugin_client(&mut WireReader::new(&req))
        .expect("client call");
    let got = raw(&mut s, 0, BlockEntityData::ID);
    assert_eq!(got.len(), 1);
    let packet = BlockEntityData::decode(&mut got[0].as_slice()).expect("packet");
    let Tag::Compound(tag) = packet.tag else {
        panic!("a compound");
    };
    // The client sees the sign text but not the plugin data.
    assert!(tag.contains_key("front_text"));
    assert!(!tag.contains_key("PublicBukkitValues"));
}

// The window and title of the last screen that opened.
fn screen(s: &mut TestServer) -> Option<(i32, String)> {
    let shown = sent::<OpenScreen>(s, 0).pop()?;
    Some((shown.container_id, shown.title.to_json().to_string()))
}

#[test]
fn a_plugin_renames_the_open_menu() {
    let mut s = TestServer::new("link-title");
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    let id = ids(&s)[0];
    let mut w = WireWriter::new();
    w.int(200).str(r#"{"text":"Before"}"#);
    w.int(0).int(0).int(0).int(0);
    s.drain();
    queue(&mut s, id, 3, w.finish());
    s.tick();
    let (window, title) = screen(&mut s).expect("a menu");
    assert!(title.contains("Before"));
    let mut w = WireWriter::new();
    w.int(window).str(r#"{"text":"After"}"#);
    s.drain();
    queue(&mut s, id, crate::plugin_menus::op::TITLE, w.finish());
    s.tick();
    let all = s.packets(0);
    let of = |id: i32| {
        all.iter()
            .position(|p| magnetite_protocol::read_varint(&mut p.as_slice()).ok() == Some(id))
    };
    let opened = of(OpenScreen::ID).expect("the same menu");
    assert!(
        Some(opened) < of(play::ContainerSetContent::ID),
        "the items follow"
    );
    let mut r = all[opened].as_slice();
    magnetite_protocol::read_varint(&mut r).expect("an id");
    let again = OpenScreen::decode(&mut r).expect("a screen");
    assert_eq!(again.container_id, window);
    assert!(again.title.to_json().to_string().contains("After"));
    // An old window is left alone.
    let mut w = WireWriter::new();
    w.int(window + 1).str(r#"{"text":"Late"}"#);
    s.drain();
    queue(&mut s, id, crate::plugin_menus::op::TITLE, w.finish());
    s.tick();
    assert!(screen(&mut s).is_none());
}

#[test]
fn a_plugin_opens_the_trades_of_a_villager() {
    let mut s = TestServer::new("link-villager");
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    let id = ids(&s)[0];
    let at = s.game.entities.get(id).expect("player").pos;
    let spot = [at.x + 2.0, at.y, at.z];
    let villager = s.game.summon("minecraft:villager", spot).expect("villager");
    let e = s.game.entities.get_mut(villager).expect("villager");
    e.set_profession("farmer");
    s.drain();
    let mut w = WireWriter::new();
    w.int(villager).str("");
    queue(&mut s, id, crate::plugin_menus::op::OPEN_ENTITY, w.finish());
    s.tick();
    let (_, title) = screen(&mut s).expect("a menu");
    assert!(
        title.contains("entity.minecraft.villager.farmer"),
        "{title}"
    );
    let trader = s
        .game
        .entities
        .get(villager)
        .and_then(|e| e.trading_player());
    assert_eq!(trader, Some(id));
}

#[test]
fn a_work_station_closes_once_its_block_is_gone() {
    let mut s = TestServer::new("link-station");
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    let id = ids(&s)[0];
    let at = s.game.entities.get(id).expect("player").pos;
    let pos = [at.x as i32 + 1, at.y as i32, at.z as i32];
    let table = magnetite_data::blocks::default_state("crafting_table").expect("table");
    s.game.set_block_with_light(pos, table);
    let mut w = WireWriter::new();
    w.int(200)
        .str("")
        .int(pos[0])
        .int(pos[1])
        .int(pos[2])
        .int(1);
    queue(&mut s, id, 3, w.finish());
    s.drain();
    s.tick();
    assert!(screen(&mut s).is_some());
    s.drain();
    s.tick();
    let closed = play::ContainerClose::ID;
    assert!(raw(&mut s, 0, closed).is_empty(), "the table still stands");
    s.game.set_block_with_light(pos, 0);
    s.drain();
    s.tick();
    assert_eq!(raw(&mut s, 0, closed).len(), 1);
}

#[test]
fn players_count_the_ticks_they_lived() {
    let mut s = TestServer::new("link-lived");
    s.join(0, 1, false);
    s.tick();
    let id = ids(&s)[0];
    let before = s.game.entities.get(id).expect("player").lived();
    s.tick();
    s.tick();
    let e = s.game.entities.get_mut(id).expect("player");
    assert_eq!(e.lived(), before + 2);
    e.set_lived(5000);
    let mut tag = Compound::new();
    crate::plugin_player::save(e, &mut tag);
    e.set_lived(1);
    crate::plugin_player::load(e, &tag);
    assert_eq!(e.lived(), 5000);
}

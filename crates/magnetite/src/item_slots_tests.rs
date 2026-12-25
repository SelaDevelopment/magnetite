use crate::game::test_server::TestServer;
use magnetite_entity::mob::equip;
use magnetite_entity::slot_source::SlotOwner;
use magnetite_protocol::types::ItemStack;
use magnetite_world::{BlockEntity, ChunkPos};

fn server(name: &str) -> (TestServer, i32, [i32; 3]) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let sp = s.game.spawn.map(|v| v.floor() as i32);
    let chest = [sp[0] + 3, sp[1], sp[2] + 3];
    let state = magnetite_data::blocks::default_state("minecraft:chest").expect("chest");
    s.game.set_blocks_with_light(&[(chest, state)]);
    let c = s
        .game
        .chunks
        .get_mut(&ChunkPos::new(chest[0] >> 4, chest[2] >> 4))
        .expect("chunk")
        .inner_mut();
    if c.block_entity(chest[0], chest[1], chest[2]).is_none() {
        c.set_block_entity(
            chest[0],
            chest[1],
            chest[2],
            BlockEntity::new("minecraft:chest"),
        );
    }
    (s, pid, chest)
}

fn run(s: &mut TestServer, line: &str) -> (i32, String) {
    s.game.run_console_capture(line)
}

fn at(p: [i32; 3]) -> String {
    format!("{} {} {}", p[0], p[1], p[2])
}

fn stack(s: &TestServer, owner: SlotOwner, slot: i32) -> ItemStack {
    s.game.slot_stack(owner, slot).expect("slot")
}

fn name(st: &ItemStack) -> &'static str {
    magnetite_inventory::stack::item_name(st.item)
}

fn zombie(s: &mut TestServer) -> i32 {
    let sp = s.game.spawn;
    s.game
        .summon("minecraft:zombie", [sp[0] + 0.5, sp[1], sp[2] + 6.5])
        .expect("zombie")
}

#[test]
fn modify_counts_every_slot_it_sets() {
    let (mut s, _, chest) = server("item-modify");
    run(
        &mut s,
        &format!(
            "item replace block {} container.4 with minecraft:stone",
            at(chest)
        ),
    );
    let line = format!(
        "item modify block {} container.* {{function:\"minecraft:set_count\",count:5}}",
        at(chest)
    );
    let (n, out) = run(&mut s, &line);
    assert_eq!(n, 27, "{out}");
    assert_eq!(stack(&s, SlotOwner::Block(chest), 4).count, 5);
    assert!(stack(&s, SlotOwner::Block(chest), 3).is_empty());
}

#[test]
fn worn_slots_only_take_what_goes_there() {
    let (mut s, _, _) = server("item-worn");
    let z = zombie(&mut s);
    let sel = "@e[type=zombie,limit=1]";
    let (n, out) = run(
        &mut s,
        &format!("item replace entity {sel} armor.chest with minecraft:stone"),
    );
    assert_eq!(n, 0);
    assert!(out.contains("No targets accepted item"), "{out}");
    let (n, out) = run(
        &mut s,
        &format!("item replace entity {sel} armor.head with minecraft:stone"),
    );
    assert_eq!(n, 1, "{out}");
    let (n, _) = run(
        &mut s,
        &format!("item replace entity {sel} armor.chest with minecraft:iron_chestplate"),
    );
    assert_eq!(n, 1);
    let e = s.game.ent(z).expect("zombie");
    assert_eq!(
        name(&e.equipment(equip::CHEST)),
        "minecraft:iron_chestplate"
    );
    assert_eq!(name(&e.equipment(equip::HEAD)), "minecraft:stone");
}

#[test]
fn stacks_past_their_max_are_refused() {
    let (mut s, _, chest) = server("item-overstack");
    let (n, out) = run(
        &mut s,
        &format!(
            "item replace block {} container.0 with minecraft:ender_pearl 17",
            at(chest)
        ),
    );
    assert_eq!(n, 0);
    assert!(
        out.contains("minecraft:ender_pearl can only stack up to 16"),
        "{out}"
    );
}

#[test]
fn player_cursor_crafting_grid_and_ender_chest_are_slots() {
    let (mut s, pid, _) = server("item-player");
    for (slot, n) in [
        ("player.cursor", 499),
        ("player.crafting.2", 502),
        ("enderchest.5", 205),
        ("hotbar.3", 3),
    ] {
        let (r, out) = run(
            &mut s,
            &format!("item replace entity @a {slot} with minecraft:apple"),
        );
        assert_eq!(r, 1, "{slot} {out}");
        assert_eq!(
            name(&stack(&s, SlotOwner::Entity(pid), n)),
            "minecraft:apple",
            "{slot}"
        );
    }
    assert_eq!(
        run(
            &mut s,
            "execute if items entity @a enderchest.* minecraft:apple"
        )
        .0,
        1
    );
    assert_eq!(
        run(&mut s, "execute if slots entity @a player.crafting.*").0,
        4
    );
    assert_eq!(
        run(&mut s, "item replace entity @a saddle with minecraft:apple").0,
        0,
        "the saddle slot takes saddles only"
    );
    let (r, out) = run(
        &mut s,
        "item replace entity @a saddle with minecraft:saddle",
    );
    assert_eq!(r, 1, "{out}");
    let p = s.game.ent(pid).unwrap();
    let mut tag = magnetite_nbt::Compound::new();
    crate::containers::save(p, &mut tag);
    assert!(
        format!("{tag:?}").contains("saddle"),
        "a worn saddle is saved with the equipment"
    );
}

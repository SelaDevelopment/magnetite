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
fn replace_puts_one_stack_and_fill_fills_every_slot() {
    let (mut s, _, chest) = server("item-fill");
    let (n, out) = run(
        &mut s,
        &format!(
            "item replace block {} container.* with minecraft:stone 3",
            at(chest)
        ),
    );
    assert_eq!(n, 1, "{out}");
    assert!(out.contains("Replaced 1 slot(s) at"), "{out}");
    let (n, _) = run(
        &mut s,
        &format!(
            "item fill block {} container.* with minecraft:dirt",
            at(chest)
        ),
    );
    assert_eq!(n, 27);
    for i in 0..27 {
        assert_eq!(
            name(&stack(&s, SlotOwner::Block(chest), i)),
            "minecraft:dirt"
        );
    }
}

#[test]
fn override_empties_the_slots_left_over_and_replace_keeps_them() {
    let (mut s, _, chest) = server("item-override");
    run(
        &mut s,
        &format!(
            "item fill block {} container.* with minecraft:dirt",
            at(chest)
        ),
    );
    run(
        &mut s,
        &format!(
            "item replace block {} container.26 with minecraft:stone",
            at(chest)
        ),
    );
    let line = format!(
        "item override block {} container.* from block {} container.26",
        at(chest),
        at(chest)
    );
    assert_eq!(run(&mut s, &line).0, 27);
    assert_eq!(
        name(&stack(&s, SlotOwner::Block(chest), 0)),
        "minecraft:stone"
    );
    assert!(stack(&s, SlotOwner::Block(chest), 1).is_empty());
    assert!(stack(&s, SlotOwner::Block(chest), 26).is_empty());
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
fn bytes_work_in_inline_modifiers_sources_and_predicates() {
    let (mut s, _, chest) = server("item-bytes");
    let block = SlotOwner::Block(chest);
    let at = at(chest);
    run(
        &mut s,
        &format!("item fill block {at} container.* with minecraft:firework_rocket"),
    );
    let limit =
        "{type:\"limit_slots\",limit:1b,slot_source:{type:\"slot_range\",slots:\"container.*\"}}";
    let modify = format!(
        "item modify block {at} {limit} [{{function:\"set_count\",count:5b}},{{function:\"set_components\",components:{{fireworks:{{flight_duration:3b}},custom_data:{{a:1b}}}}}}]"
    );
    let (n, out) = run(&mut s, &modify);
    assert_eq!(n, 1, "{out}");
    let first = s.game.slot_nbt(block, 0).expect("slot");
    assert_eq!(stack(&s, block, 0).count, 5);
    assert_eq!(stack(&s, block, 1).count, 1);
    let comps = format!("{:?}", first.get("components"));
    assert!(comps.contains("\"a\": Byte(1)"), "{comps}");
    let filtered = "{type:\"filtered\",item_filter:{count:5b,predicates:{fireworks:{flight_duration:{min:3b}},custom_data:{a:1b}}},slot_source:{type:\"slot_range\",slots:\"container.*\"}}";
    let (n, out) = run(&mut s, &format!("execute if slots block {at} {filtered}"));
    assert_eq!(n, 1, "{out}");
    let (n, out) = run(
        &mut s,
        "execute if predicate {condition:\"value_check\",value:3b,range:{min:2b,max:4b}} run experience query @a[limit=1] levels",
    );
    assert_eq!(n, 0, "{out}");
    assert!(out.contains("experience levels"), "{out}");
}

#[test]
fn slots_a_target_lacks_fail_with_the_slot_name_or_unnamed() {
    let (mut s, _, _) = server("item-noslot");
    zombie(&mut s);
    let sel = "@e[type=zombie,limit=1]";
    let (n, out) = run(
        &mut s,
        &format!("item replace entity {sel} horse.0 with minecraft:stone"),
    );
    assert_eq!(n, 0);
    assert!(
        out.contains("The target does not have slot horse.0"),
        "{out}"
    );
    let (n, out) = run(
        &mut s,
        &format!("item replace entity {sel} {{type:\"empty\"}} with minecraft:stone"),
    );
    assert_eq!(n, 0);
    assert!(
        out.contains("The target does not have the specified slots"),
        "{out}"
    );
    let (_, out) = run(
        &mut s,
        &format!("item replace entity {sel} minecraft:nope with minecraft:stone"),
    );
    assert!(out.contains("Can't find element 'minecraft:nope'"), "{out}");
    let (_, out) = run(
        &mut s,
        &format!("item replace entity {sel} weapon from entity {sel} horse.*"),
    );
    assert!(
        out.contains("The source does not have slot horse.*"),
        "{out}"
    );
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

#[test]
fn inline_sources_filter_limit_and_reach_into_bundles() {
    let (mut s, _, chest) = server("item-inline");
    let limited =
        "{type:\"limit_slots\",limit:2,slot_source:{type:\"slot_range\",slots:\"container.*\"}}";
    assert_eq!(
        run(
            &mut s,
            &format!(
                "item fill block {} {limited} with minecraft:dirt",
                at(chest)
            )
        )
        .0,
        2
    );
    let filtered = "{type:\"filtered\",item_filter:{items:\"minecraft:dirt\"},slot_source:{type:\"slot_range\",slots:\"container.*\"}}";
    assert_eq!(
        run(
            &mut s,
            &format!("execute if slots block {} {filtered}", at(chest))
        )
        .0,
        2
    );
    run(
        &mut s,
        &format!(
            "item replace block {} container.10 with minecraft:bundle",
            at(chest)
        ),
    );
    let inside = "{type:\"contents\",component:\"bundle_contents\",slot_source:{type:\"slot_range\",slots:\"container.10\"}}";
    let (n, out) = run(
        &mut s,
        &format!(
            "item fill block {} {inside} with minecraft:stone 16",
            at(chest)
        ),
    );
    assert_eq!(n, 4, "{out}");
    assert_eq!(
        run(
            &mut s,
            &format!(
                "execute if items block {} {inside} minecraft:stone",
                at(chest)
            )
        )
        .0,
        64
    );
    assert_eq!(
        run(
            &mut s,
            &format!(
                "execute if items block {} container.* *[count~{{min:2}}]",
                at(chest)
            )
        )
        .0,
        0
    );
}

#[test]
fn data_pack_slot_sources_resolve_by_id() {
    let (mut s, _, chest) = server("item-registry");
    let def = serde_json::json!({"type": "minecraft:slot_range", "slots": "container.3"});
    s.game
        .world
        .cmd
        .library
        .json
        .entry("slot_source".into())
        .or_default()
        .insert("test:third".into(), def);
    assert_eq!(
        run(
            &mut s,
            &format!(
                "item replace block {} test:third with minecraft:stone",
                at(chest)
            )
        )
        .0,
        1
    );
    assert_eq!(
        name(&stack(&s, SlotOwner::Block(chest), 3)),
        "minecraft:stone"
    );
    let this = "{type:\"slot_range\",source:\"attacker\",slots:\"weapon\"}";
    let (n, out) = run(
        &mut s,
        &format!(
            "item replace block {} {this} with minecraft:stone",
            at(chest)
        ),
    );
    assert_eq!(n, 0);
    assert!(out.contains("Argument validation failed"), "{out}");
}

const LOOT: &str = "LootTable:\"minecraft:chests/simple_dungeon\",LootTableSeed:7L";

// Puts an unopened dungeon chest at a position.
fn seal(s: &mut TestServer, chest: [i32; 3]) {
    for kind in ["air", "chest"] {
        let data = if kind == "air" {
            String::new()
        } else {
            format!("{{{LOOT}}}")
        };
        run(s, &format!("setblock {} minecraft:{kind}{data}", at(chest)));
    }
    assert!(sealed(s, chest));
}

fn sealed(s: &TestServer, p: [i32; 3]) -> bool {
    let chunk = s.game.chunks.get(&ChunkPos::new(p[0] >> 4, p[2] >> 4));
    // Safe because the test runs no stage.
    let chunk = unsafe { chunk.expect("chunk").get() };
    let be = chunk.block_entity(p[0], p[1], p[2]).expect("chest");
    be.data.contains_key("LootTable")
}

fn filled(s: &TestServer, owner: SlotOwner) -> usize {
    (0..27).filter(|&i| !stack(s, owner, i).is_empty()).count()
}

#[test]
fn commands_that_read_slots_roll_the_loot_of_a_chest() {
    let (mut s, _, chest) = server("item-sealed");
    let here = SlotOwner::Block(chest);
    let beside = [chest[0], chest[1], chest[2] + 2];
    run(&mut s, &format!("setblock {} minecraft:chest", at(beside)));
    // Counting plain slots looks at no item, so the loot stays.
    seal(&mut s, chest);
    let (n, out) = run(
        &mut s,
        &format!("execute if slots block {} container.*", at(chest)),
    );
    assert_eq!(n, 27, "{out}");
    assert!(sealed(&s, chest));
    let reads = [
        "execute if items block {} container.* *",
        "execute if slots block {} {type:\"filtered\",item_filter:{},slot_source:{type:\"slot_range\",slots:\"container.*\"}}",
        "item replace block {to} container.* from block {} container.*",
        "item modify block {} container.* {type:\"set_count\",count:1}",
        "loot insert {} loot minecraft:blocks/dirt",
    ];
    for line in reads {
        seal(&mut s, chest);
        let line = line.replace("{to}", &at(beside));
        let (_, out) = run(&mut s, &line.replacen("{}", &at(chest), 1));
        assert!(!sealed(&s, chest), "{line} {out}");
        assert!(filled(&s, here) > 1, "{line} {out}");
    }
    // The copy holds what rolled, and a slot that is replaced leaves the rest of the loot.
    seal(&mut s, chest);
    let copy = format!(
        "item replace block {} container.* from block {} container.*",
        at(beside),
        at(chest)
    );
    run(&mut s, &copy);
    assert_eq!(filled(&s, SlotOwner::Block(beside)), filled(&s, here));
    seal(&mut s, chest);
    let put = format!(
        "item replace block {} container.0 with minecraft:stone",
        at(chest)
    );
    run(&mut s, &put);
    assert_eq!(name(&stack(&s, here, 0)), "minecraft:stone");
    assert!(filled(&s, here) > 1);
}

#[test]
fn commands_that_read_slots_roll_the_loot_of_a_minecart() {
    let (mut s, _, chest) = server("item-sealed-cart");
    let lines = [
        "execute if items entity @e[type=minecraft:chest_minecart] container.* *",
        "item replace entity @e[type=minecraft:chest_minecart] container.0 with minecraft:stone",
        "loot replace entity @e[type=minecraft:chest_minecart] container.0 loot minecraft:blocks/dirt",
    ];
    for line in lines {
        run(&mut s, "kill @e[type=minecraft:chest_minecart]");
        let summon = format!("summon minecraft:chest_minecart {} {{{LOOT}}}", at(chest));
        run(&mut s, &summon);
        let find = |s: &TestServer| {
            s.game.entities.ids().into_iter().find(|id| {
                let e = s.game.ent(*id);
                e.is_some_and(|e| !e.removed && e.kind.name == "minecraft:chest_minecart")
            })
        };
        let cart = find(&s).expect("minecart");
        let held =
            |s: &TestServer| crate::plugin_entity_ext::sealed(s.game.ent(cart).expect("minecart"));
        assert!(held(&s));
        let count = "execute if slots entity @e[type=minecraft:chest_minecart] container.*";
        assert_eq!(run(&mut s, count).0, 27);
        assert!(held(&s), "counting slots reads no item");
        let (_, out) = run(&mut s, line);
        assert!(!held(&s), "{line} {out}");
        assert!(filled(&s, SlotOwner::Entity(cart)) > 1, "{line} {out}");
    }
}

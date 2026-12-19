use super::*;
use magnetite_protocol::types::command::CoordKind;

fn plain(parser: PlainParser) -> ArgumentParser {
    ArgumentParser::Plain(parser)
}

// How far an argument reads or the place and key of its error.
fn read_as(parser: &ArgumentParser, text: &str) -> Result<usize, (Option<usize>, String)> {
    let mut r = Reader::new(text, 0);
    match read(&Rules::PLAIN, parser, &mut r) {
        Ok(()) => Ok(r.pos),
        Err(e) => {
            let json = e.message.to_json();
            let key = json["translate"].as_str().unwrap_or_default();
            Err((e.at, key.to_owned()))
        }
    }
}

fn check(parser: ArgumentParser, good: &[(&str, usize)], bad: &[(&str, usize, &str)]) {
    for (text, end) in good {
        assert_eq!(read_as(&parser, text), Ok(*end), "{parser:?} {text}");
    }
    for (text, at, key) in bad {
        let wanted = Err((Some(*at), (*key).to_owned()));
        assert_eq!(read_as(&parser, text), wanted, "{parser:?} {text}");
    }
}

#[test]
fn numbers_have_bounds() {
    let int = ArgumentParser::Integer {
        min: Some(1),
        max: Some(9),
    };
    let bad = [
        ("0", 0, "argument.integer.low"),
        ("10", 0, "argument.integer.big"),
        ("a", 0, "parsing.int.expected"),
        ("1.0", 0, "parsing.int.invalid"),
    ];
    check(int, &[("5 x", 1)], &bad);
    let time = ArgumentParser::Time {
        min: Some(1),
        max: None,
    };
    let bad = [
        ("0", 1, "argument.time.tick_count_too_low"),
        ("5x", 2, "argument.time.invalid_unit"),
        ("999999999d", 10, "argument.time.tick_count_too_high"),
    ];
    check(time, &[("1.5s", 4), ("0.5d x", 4), ("7t", 2)], &bad);
    assert_eq!(crate::args::ticks("1.5s"), Some(30));
    assert_eq!(crate::args::ticks("0.02t"), Some(0));
}

#[test]
fn positions_do_not_mix_their_kinds() {
    let bad = [
        ("1 2", 0, "argument.pos3d.incomplete"),
        ("1 2 ", 4, "argument.pos.missing.int"),
        ("1 ^ 3", 2, "argument.pos.mixed"),
        ("^ 1 ^", 0, "argument.pos.mixed"),
        ("1.5 2 3", 0, "parsing.int.invalid"),
    ];
    let good = [("1 2 3", 5), ("~ ~1.5 ~-2 x", 10), ("^ ^ ^1", 6)];
    check(plain(PlainParser::BlockPos), &good, &bad);
    let vec2 = ArgumentParser::Coords {
        kind: CoordKind::Vec2,
        auto_center: true,
    };
    let bad = [("1", 0, "argument.pos2d.incomplete")];
    check(vec2, &[("1.5 ~", 5), ("^ ^1", 4)], &bad);
    let bad = [
        ("1", 0, "argument.rotation.incomplete"),
        ("", 0, "argument.rotation.incomplete"),
        ("^ ^", 0, "argument.pos.mixed"),
    ];
    check(plain(PlainParser::Rotation), &[("~ 90.5", 6)], &bad);
}

#[test]
fn words_come_from_their_lists() {
    let bad = [("easy", 4, "argument.gamemode.invalid")];
    check(plain(PlainParser::Gamemode), &[("creative", 8)], &bad);
    let bad = [("nose", 0, "argument.anchor.invalid")];
    check(plain(PlainParser::EntityAnchor), &[("eyes", 4)], &bad);
    let bad = [
        ("xx", 2, "arguments.swizzle.invalid"),
        ("xa", 2, "arguments.swizzle.invalid"),
    ];
    check(plain(PlainParser::Swizzle), &[("zyx", 3)], &bad);
    let bad = [
        ("container.99", 12, "slot.unknown"),
        ("weapon.*", 8, "slot.only_single_allowed"),
    ];
    check(plain(PlainParser::ItemSlot), &[("hotbar.8", 8)], &bad);
    check(plain(PlainParser::ItemSlots), &[("weapon.*", 8)], &[]);
    let bad = [
        ("ff", 2, "argument.hexcolor.invalid"),
        ("fgf", 3, "command.exception"),
    ];
    check(
        plain(PlainParser::HexColor),
        &[("F00", 3), ("00ff7f", 6)],
        &bad,
    );
    let bad = [("5..1", 0, "argument.range.swapped")];
    check(
        plain(PlainParser::IntRange),
        &[("1..5", 4), ("..3", 3)],
        &bad,
    );
    let bad = [(
        "sidebar.team.pink",
        17,
        "argument.scoreboardDisplaySlot.invalid",
    )];
    let good = [("sidebar.team.red", 16), ("below_name", 10)];
    check(plain(PlainParser::ScoreboardSlot), &good, &bad);
    let bad = [("1-2-3", 0, "argument.uuid.invalid")];
    check(plain(PlainParser::Uuid), &[("0-0-0-0-1", 9)], &bad);
    assert_eq!(
        read_as(&plain(PlainParser::Operation), "?="),
        Err((None, "arguments.operation.invalid".to_owned()))
    );
}

#[test]
fn blocks_take_properties_and_data() {
    let bad = [
        ("#logs", 0, "argument.block.tag.disallowed"),
        ("nothing", 0, "argument.block.id.invalid"),
        ("oak_log[foo=1]", 8, "argument.block.property.unknown"),
        (
            "oak_log[axis=x,axis=y]",
            15,
            "argument.block.property.duplicate",
        ),
        ("oak_log[axis=w]", 13, "argument.block.property.invalid"),
        ("oak_log[axis]", 12, "argument.block.property.novalue"),
        ("oak_log[axis=x", 14, "argument.block.property.unclosed"),
        ("oak_log[axis=x}", 14, "argument.block.property.unclosed"),
    ];
    let good = [
        ("oak_log[ axis = \"x\" ,] y", 22),
        ("chest[]{Lock:a} y", 15),
        ("stone", 5),
    ];
    check(plain(PlainParser::BlockState), &good, &bad);
    let bad = [
        ("#nothing", 0, "arguments.block.tag.unknown"),
        ("#logs[axis]", 6, "argument.block.property.novalue"),
    ];
    let good = [("#logs[axis=x,other=2]{a:1}", 26)];
    check(plain(PlainParser::BlockPredicate), &good, &bad);
}

#[test]
fn items_take_components_and_tests() {
    let bad = [
        ("nothing", 0, "argument.item.id.invalid"),
        ("stick[nothing=1]", 6, "arguments.item.component.unknown"),
        (
            "stick[map_post_processing=1]",
            6,
            "arguments.item.component.unknown",
        ),
        ("stick[damage]", 12, "parsing.expected"),
        ("stick[damage=1", 14, "parsing.expected"),
        ("stick[damage=1,", 15, "arguments.item.component.expected"),
    ];
    let good = [
        ("stick[damage=1, !lore ,custom_data={a:']'}] x", 43),
        ("stick[]", 7),
    ];
    check(plain(PlainParser::ItemStack), &good, &bad);
    let twice = read_as(&plain(PlainParser::ItemStack), "stick[damage=1,!damage]");
    let key = "arguments.item.component.repeated".to_owned();
    assert_eq!(twice, Err((None, key)));
    let bad = [
        ("#nothing", 8, "arguments.item.tag.unknown"),
        ("*[nothing]", 9, "arguments.item.component.unknown"),
        ("*[damage,]", 9, "argument.id.invalid"),
        ("*[damage=1", 10, "argument.literal.incorrect"),
        ("!", 0, "argument.id.invalid"),
    ];
    let good = [
        ("* x", 1),
        ("#swords[damage]", 15),
        ("*[ damage = 1 | !lore , count~{min:2}] x", 38),
        ("*[villager/variant~plains]", 26),
    ];
    check(plain(PlainParser::ItemPredicate), &good, &bad);
}

#[test]
fn paths_and_values_stop_at_their_end() {
    let bad = [
        ("a..b", 2, "arguments.nbtpath.node.invalid"),
        ("a{b:1}{c:1}", 6, "arguments.nbtpath.node.invalid"),
        ("a[x]", 2, "parsing.int.expected"),
        ("a[1", 3, "parsing.expected"),
    ];
    let good = [("a.\"b c\"[0][{x:1b}].d{e:2} z", 25), ("{a:1}.b", 7)];
    check(plain(PlainParser::NbtPath), &good, &bad);
    let bad = [("5", 1, "argument.nbt.expected.compound")];
    check(
        plain(PlainParser::NbtCompoundTag),
        &[("{a:[1,2]} x", 9)],
        &bad,
    );
    let bad = [("bold", 0, "argument.style.invalid")];
    check(plain(PlainParser::Style), &[("{bold:true}", 11)], &bad);
    let good = [("some:id x", 7), ("{type:\"a\"}", 10)];
    check(plain(PlainParser::Dialog), &good, &[]);
}

#[test]
fn messages_hold_selectors() {
    let read = |text: &str, allowed| message(&mut Reader::new(text, 0), allowed);
    let found = read("hi @a[limit=2], mail a@b and é@s", true).unwrap();
    let places: Vec<(usize, usize)> = found.iter().map(|(a, b, _)| (*a, *b)).collect();
    assert_eq!(places, [(3, 14), (31, 33)]);
    assert!(read("hi @a[foo=1]", true).is_err());
    assert!(read("hi @a[foo=1]", false).unwrap().is_empty());
    assert!(read(&"x".repeat(256), true).is_ok());
    assert_eq!(read(&"x".repeat(257), true).unwrap_err().at, None);
}

#[test]
fn entity_arguments_limit_what_a_selector_matches() {
    let entity = |single, players_only| ArgumentParser::Entity {
        single,
        players_only,
    };
    let bad = [("@e", 0, "argument.entity.toomany")];
    check(entity(true, false), &[("@e[limit=1]", 11), ("@s", 2)], &bad);
    let bad = [
        ("@a", 0, "argument.player.toomany"),
        ("@n", 0, "argument.player.entities"),
    ];
    check(
        entity(true, true),
        &[("@p", 2), ("@s", 2), ("Steve x", 5)],
        &bad,
    );
    let bad = [("@s", 2, "argument.player.entities")];
    check(
        plain(PlainParser::GameProfile),
        &[("@a", 2), ("a#b c", 3)],
        &bad,
    );
}

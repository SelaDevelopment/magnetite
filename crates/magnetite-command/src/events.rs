use crate::lists::Profile;
use crate::rules::{GameRules, RULES, Value};
use magnetite_data::dims;
use magnetite_entity::plugin_hooks::{self as hooks, ids};
use magnetite_text::Component;

/// The sender id of the console.
const CONSOLE: i32 = -1;
/// The sender id of a change that nobody typed.
pub const NOBODY: i32 = -3;
// The answer carries something new.
const CHANGED: u8 = 2;

/// The value plugins let a game rule take. None when one refused.
pub fn rule_change(by: Option<i32>, rule: usize, value: Value) -> Option<Value> {
    let asked = hooks::fire(ids::GAME_RULE, |p| {
        p.int(by.unwrap_or(CONSOLE))
            .str(RULES[rule].id)
            .str(&value.text());
    });
    match asked {
        Some(a) if a.cancelled() => None,
        Some(mut a) => {
            let changed = a.str().and_then(|s| GameRules::parse(rule, &s));
            changed.or(Some(value))
        }
        None => Some(value),
    }
}

/// Tells plugins that the whitelist is about to be turned on or off.
pub fn whitelist_toggle(on: bool) {
    hooks::fire(ids::WHITELIST_TOGGLE, |p| {
        p.int(i32::from(on));
    });
}

/// Asks plugins whether a player may join or leave the whitelist.
pub fn whitelist_allows(profile: &Profile, added: bool) -> bool {
    !hooks::cancelled(ids::WHITELIST_STATE, |p| {
        let (hi, lo) = profile.uuid.as_u64_pair();
        p.str(&profile.name)
            .long(hi as i64)
            .long(lo as i64)
            .int(i32::from(added));
    })
}

/// Tells plugins about the new difficulty of every world.
pub fn difficulty_change(worlds: &[String], by: Option<i32>, difficulty: i32) {
    for world in worlds.iter().filter_map(|w| dims::id_of(w)) {
        hooks::fire_in(i32::from(world), ids::DIFFICULTY, |p| {
            p.int(by.unwrap_or(CONSOLE)).int(difficulty);
        });
    }
}

/// The messages to show for a line that does not parse.
pub(crate) fn unknown_command(
    by: Option<i32>,
    line: &str,
    usual: [Component; 2],
) -> Vec<Component> {
    let asked = hooks::fire(ids::UNKNOWN_COMMAND, |p| {
        p.int(by.unwrap_or(CONSOLE)).str(line);
        for message in &usual {
            p.str(&message.to_json().to_string());
        }
    });
    match asked {
        Some(mut a) if a.has(CHANGED) => {
            let chosen = a.str().filter(|j| !j.is_empty());
            chosen.iter().map(|j| Component::from_json_str(j)).collect()
        }
        _ => usual.into(),
    }
}

/// The message of a chat command after plugins decorated it.
pub(crate) fn decorated(by: Option<i32>, message: Component) -> Component {
    let asked = hooks::fire(ids::DECORATE, |p| {
        p.int(by.unwrap_or(CONSOLE));
        p.str(&message.to_json().to_string());
    });
    match asked {
        Some(mut a) if a.has(CHANGED) => a.str().map_or(message, |j| Component::from_json_str(&j)),
        _ => message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::border::{Status, WorldBorder};
    use crate::lang::text;
    use magnetite_entity::plugin_hooks::fake;

    fn fired(kind: u16) -> usize {
        fake::fired().iter().filter(|f| f.0 == kind).count()
    }

    #[test]
    fn borders_ask_before_they_change() {
        fake::listen();
        fake::clear_answers();
        let mut b = WorldBorder::of("minecraft:the_nether");
        assert!(b.set_center(5.0, 6.0));
        let (_, payload) = fake::fired().pop().expect("an event");
        assert_eq!(payload[..4], 1i32.to_le_bytes(), "the nether");
        fake::answer_with(ids::BORDER_CENTER, 0, |p| {
            p.double(1.0).double(2.0);
        });
        assert!(b.set_center(50.0, 60.0));
        assert_eq!((b.center_x, b.center_z), (1.0, 2.0));
        fake::answer(ids::BORDER_CENTER, vec![1]);
        assert!(!b.set_center(50.0, 60.0));
        assert_eq!((b.center_x, b.center_z), (1.0, 2.0));

        fake::answer(ids::BORDER_BOUNDS, vec![1]);
        assert!(!b.set_size(100.0));
        assert_eq!(b.size(), crate::border::MAX_SIZE);
        // A plugin turns a jump into a move.
        fake::answer_with(ids::BORDER_BOUNDS, 0, |p| {
            p.double(200.0).long(2);
        });
        assert!(b.set_size(100.0));
        assert_eq!(b.status(), Status::Shrinking);
        assert_eq!(b.lerp_target(), 200.0);
        fake::fired();
        b.tick();
        assert_eq!(fired(ids::BORDER_FINISH), 0);
        b.tick();
        assert_eq!(fired(ids::BORDER_FINISH), 1);
        assert_eq!(b.size(), 200.0);
        fake::clear_answers();
    }

    #[test]
    fn plugins_change_rules_and_unknown_command_messages() {
        fake::listen();
        fake::clear_answers();
        let rule = crate::rules::index_of("keep_inventory").expect("a rule");
        assert_eq!(
            rule_change(None, rule, Value::Bool(true)),
            Some(Value::Bool(true))
        );
        fake::answer_with(ids::GAME_RULE, 0, |p| {
            p.str("false");
        });
        assert_eq!(
            rule_change(None, rule, Value::Bool(true)),
            Some(Value::Bool(false))
        );
        fake::answer(ids::GAME_RULE, vec![1]);
        assert_eq!(rule_change(Some(3), rule, Value::Bool(true)), None);

        let usual = || [text("Unknown"), text("here")];
        assert_eq!(unknown_command(None, "fly", usual()).len(), 2);
        fake::answer_with(ids::UNKNOWN_COMMAND, CHANGED, |p| {
            p.str("\"No such thing\"");
        });
        let shown = unknown_command(Some(3), "fly", usual());
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].plain_text(), "No such thing");
        fake::answer_with(ids::UNKNOWN_COMMAND, CHANGED, |p| {
            p.str("");
        });
        assert!(unknown_command(None, "fly", usual()).is_empty());

        assert_eq!(decorated(None, text("hi")).plain_text(), "hi");
        fake::answer_with(ids::DECORATE, CHANGED, |p| {
            p.str("\"hey\"");
        });
        assert_eq!(decorated(Some(3), text("hi")).plain_text(), "hey");
        fake::clear_answers();
    }

    #[test]
    fn whitelist_and_difficulty_changes_are_told() {
        fake::listen();
        fake::clear_answers();
        let profile = Profile {
            uuid: uuid::Uuid::nil(),
            name: "Steve".into(),
        };
        assert!(whitelist_allows(&profile, true));
        fake::answer(ids::WHITELIST_STATE, vec![1]);
        assert!(!whitelist_allows(&profile, false));
        fake::fired();
        whitelist_toggle(true);
        assert_eq!(fired(ids::WHITELIST_TOGGLE), 1);
        let worlds = [
            "minecraft:overworld".to_owned(),
            "minecraft:the_end".to_owned(),
        ];
        difficulty_change(&worlds, None, 2);
        assert_eq!(fired(ids::DIFFICULTY), 2);
        fake::clear_answers();
    }
}

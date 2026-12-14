// Display names, the name of an entity in its team colors with a tooltip and a whisper link.

use crate::game::GameEntity;
use magnetite_command::score::{COLORS, Scoreboard, Team};
use magnetite_command::util::bracketed;
use magnetite_entity::item_to_nbt;
use magnetite_inventory::stack::{component, is_enchanted};
use magnetite_nbt::{Compound, Tag};
use magnetite_net::Link;
use magnetite_protocol::types::{ComponentValue, ItemStack};
use magnetite_text::{ClickEvent, Component, HoverEvent, NamedColor};
use std::sync::Arc;

/// How a team dresses the names of its members, copied so every stage can read it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Look {
    prefix: Component,
    suffix: Component,
    color: Option<NamedColor>,
}

impl Look {
    /// The look of a team.
    pub(crate) fn of(team: &Team) -> Self {
        Self {
            prefix: team.prefix.clone(),
            suffix: team.suffix.clone(),
            color: team.color.map(|i| COLORS[i]),
        }
    }

    // Puts the prefix, the suffix and the color on a name.
    fn dress(&self, name: Component) -> Component {
        let full = Component::text("")
            .append(self.prefix.clone())
            .append(name)
            .append(self.suffix.clone());
        match self.color {
            Some(c) => full.color(c),
            None => full,
        }
    }
}

/// Scoreboard holder name of an entity, the player name or the UUID.
pub(crate) fn holder(e: &GameEntity) -> String {
    match e.player() {
        Some(p) => p.link.profile.name.clone(),
        None => e.uuid.to_string(),
    }
}

// Adds the tooltip and the text a shift click inserts.
fn decorate(
    look: Option<&Look>,
    name: Component,
    kind: &str,
    uuid: uuid::Uuid,
    insertion: String,
) -> Component {
    let mut tip = Compound::new();
    tip.insert("action".into(), Tag::String("show_entity".into()));
    tip.insert("id".into(), Tag::String(kind.to_owned()));
    tip.insert("uuid".into(), Tag::String(uuid.to_string()));
    tip.insert("name".into(), name.to_nbt());
    let mut out = match look {
        Some(l) => l.dress(name),
        None => name,
    };
    out.style.hover = Some(Box::new(HoverEvent::Other(tip)));
    out.style.insertion = Some(insertion);
    out
}

// The display name of a player, which a click turns into a whisper.
fn of_player(look: Option<&Look>, uuid: uuid::Uuid, name: &str) -> Component {
    let text = Component::text(name);
    let mut out = decorate(look, text, "minecraft:player", uuid, name.to_owned());
    let whisper = ClickEvent::SuggestCommand(format!("/tell {name} "));
    out.style.click = Some(Box::new(whisper));
    out
}

/// The display name of a connected player.
pub(crate) fn player_name(teams: &Scoreboard, link: &Link) -> Component {
    let name = &link.profile.name;
    let look = teams.team_of(name).map(Look::of);
    of_player(look.as_ref(), link.uuid(), name)
}

/// The display name of an entity. Without teams a player wears the look it last got.
pub(crate) fn display_name(teams: Option<&Scoreboard>, e: &GameEntity) -> Component {
    let known = teams.map(|t| t.team_of(&holder(e)).map(|t| Arc::new(Look::of(t))));
    if let Some(p) = e.player() {
        let look = known.unwrap_or_else(|| p.survival.look.clone());
        return of_player(look.as_deref(), e.uuid, &p.link.profile.name);
    }
    let name = crate::commands::entity_name(e);
    let look = known.flatten();
    decorate(
        look.as_deref(),
        name,
        e.kind.name,
        e.uuid,
        e.uuid.to_string(),
    )
}

// The color of the rarity of a stack, which enchantments raise.
fn rarity(stack: &ItemStack) -> NamedColor {
    let base = match component(stack, "rarity") {
        Some(ComponentValue::VarInt(n)) => *n,
        _ => {
            let own = magnetite_data::item_components::by_id(stack.item, "minecraft:rarity");
            match own.and_then(|v| v.as_str()) {
                Some("uncommon") => 1,
                Some("rare") => 2,
                Some("epic") => 3,
                _ => 0,
            }
        }
    };
    let level = match base {
        0 | 1 if is_enchanted(stack) => 2,
        2 if is_enchanted(stack) => 3,
        n => n,
    };
    match level {
        1 => NamedColor::Yellow,
        2 => NamedColor::Aqua,
        3 => NamedColor::LightPurple,
        _ => NamedColor::White,
    }
}

/// The bracketed name of a renamed stack with its tooltip, none when it was never renamed.
pub(crate) fn renamed_item(stack: &ItemStack) -> Option<Component> {
    if stack.is_empty() {
        return None;
    }
    let Some(ComponentValue::Text(name)) = component(stack, "custom_name") else {
        return None;
    };
    let name = Component::text("").append(name.clone()).italic(true);
    let mut out = bracketed(name).color(rarity(stack));
    let mut tip = item_to_nbt(stack);
    tip.insert("action".into(), Tag::String("show_item".into()));
    out.style.hover = Some(Box::new(HoverEvent::Other(tip)));
    Some(out)
}

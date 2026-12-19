use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use magnetite_nbt::{Compound, Tag};
use magnetite_text::{ClickEvent, Component, Content, NamedColor};
use uuid::Uuid;

type R = Result<i32, CommandError>;

/// Whose profile to look up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileAsk {
    Name(String),
    Id(Uuid),
}

impl ProfileAsk {
    fn shown(&self) -> (&'static str, Component) {
        match self {
            ProfileAsk::Name(n) => ("name", text(n)),
            ProfileAsk::Id(id) => ("id", text(id.to_string())),
        }
    }

    /// The message for a profile in its saved form.
    pub fn found(&self, profile: &Tag) -> Component {
        let (kind, who) = self.shown();
        report(kind, who, profile)
    }

    /// The message when nobody has the name or the id.
    pub fn missing(&self) -> Component {
        let (kind, who) = self.shown();
        tr(&format!("commands.fetchprofile.{kind}.failure"), vec![who]).color(NamedColor::Red)
    }
}

// What to do with a profile as clickable texts.
fn report(kind: &str, who: Component, profile: &Tag) -> Component {
    let saved = profile.to_string();
    let mut head = Compound::new();
    head.insert("player".to_owned(), profile.clone());
    let face = Component {
        content: Content::Other(Box::new(head.clone())),
        ..Component::default()
    };
    let copy = tr("commands.fetchprofile.copy_component", vec![]);
    let give = tr("commands.fetchprofile.give_item", vec![]);
    let summon = tr("commands.fetchprofile.summon_mannequin", vec![]);
    let copy_text = tr(
        "commands.fetchprofile.copy_text",
        vec![face.color(NamedColor::White)],
    );
    let item = format!("give @s minecraft:player_head[profile={saved}]");
    let mob = format!("summon minecraft:mannequin ~ ~ ~ {{profile:{saved}}}");
    let choices = [
        (copy, ClickEvent::CopyToClipboard(saved)),
        (give, ClickEvent::RunCommand(item)),
        (summon, ClickEvent::RunCommand(mob)),
        (
            copy_text,
            ClickEvent::CopyToClipboard(Tag::Compound(head).to_string()),
        ),
    ];
    let mut all = text("");
    for (i, (label, click)) in choices.into_iter().enumerate() {
        if i > 0 {
            all = all.append(text(" "));
        }
        let mut label = label.color(NamedColor::Green);
        label.style.click = Some(Box::new(click));
        all = all.append(tr("chat.square_brackets", vec![label]));
    }
    tr(
        &format!("commands.fetchprofile.{kind}.success"),
        vec![who, all],
    )
}

/// The message about the profile of an entity.
pub fn entity_report(name: Component, profile: &Tag) -> Component {
    report("entity", name, profile)
}

/// The fetchprofile command.
pub fn fetchprofile(c: &mut Ctx) -> R {
    let ask = if c.has("name") {
        ProfileAsk::Name(c.arg("name").unwrap_or("").to_owned())
    } else if c.has("id") {
        let id = c.arg("id").and_then(crate::args::uuid);
        ProfileAsk::Id(id.ok_or_else(|| tr("argument.uuid.invalid", vec![]))?)
    } else {
        let who = c.targets("entity", false, true)?.remove(0);
        let name = c.named(&who);
        let Some(profile) = c.server.avatar_profile(&who) else {
            return Err(tr("commands.fetchprofile.no_profile", vec![name]).into());
        };
        c.ok(entity_report(name, &profile), false);
        return Ok(1);
    };
    // Who gives the output away at the end of the command misses the answer.
    let gone = c.env.silent || c.env.trace.is_some() || c.env.block.is_some();
    let to = c.env.receiver(c.source);
    let remote = to.is_none() && c.server.remote_console();
    if !gone && !remote {
        c.server.fetch_profile(ask, to);
    }
    Ok(1)
}

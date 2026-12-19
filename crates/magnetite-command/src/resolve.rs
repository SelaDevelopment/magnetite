// Fills in the score, selector and NBT parts of texts.

use crate::data::DataTarget;
use crate::dispatch::CommandError;
use crate::lang::text;
use crate::nbtpath::NbtPath;
use crate::selector::{Selector, Source, Target};
use crate::server::Server;
use crate::state::{CommandState, normalize};
use crate::util::{err, holder_name};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::ScoreNumberFormat;
use magnetite_text::{Component, Content, HoverEvent, NamedColor, Style};

// Nesting that is still filled in.
const DEEPEST: u32 = 100;
// NBT parts one text may look up.
const MOST: u32 = 65_536;

type R = Result<Component, CommandError>;

/// What the parts of a text look up.
pub trait Lookup {
    /// The entities a selector finds for a source in a world.
    fn find(&self, s: &Selector, by: &Source, dim: &str) -> Result<Vec<Target>, CommandError>;
    /// One entity by id.
    fn who(&self, id: i32) -> Option<Target>;
    /// Scores, storage and tags.
    fn state(&self) -> &CommandState;
    /// Data of an entity.
    fn entity_data(&self, who: &Target) -> Option<Compound>;
    /// Data of a block entity in a loaded chunk.
    fn block_data(&self, at: [i32; 3]) -> Option<Compound>;
    /// The name messages show for an entity.
    fn shown_name(&self, who: &Target) -> Component;
}

impl Lookup for &dyn Server {
    fn find(&self, s: &Selector, by: &Source, dim: &str) -> Result<Vec<Target>, CommandError> {
        s.find(*self, by, dim)
    }

    fn who(&self, id: i32) -> Option<Target> {
        self.entity(id)
    }

    fn state(&self) -> &CommandState {
        self.cmd()
    }

    fn entity_data(&self, who: &Target) -> Option<Compound> {
        DataTarget::Entity(who.clone()).get(*self).ok()
    }

    fn block_data(&self, at: [i32; 3]) -> Option<Compound> {
        self.block_entity_nbt(at).filter(|_| self.is_loaded(at))
    }

    fn shown_name(&self, who: &Target) -> Component {
        Server::shown_name(*self, who)
    }
}

/// True when a text has parts to fill in.
pub fn unfilled(c: &Component) -> bool {
    let content = match &c.content {
        Content::Translate { args, .. } => args.iter().any(unfilled),
        Content::Other(_) => true,
        _ => false,
    };
    let tip = match c.style.hover.as_deref() {
        Some(HoverEvent::Text(t)) => unfilled(t),
        _ => false,
    };
    content || tip || c.extra.iter().any(unfilled)
}

/// Fills in texts for one source.
pub struct Resolver<'a> {
    world: &'a dyn Lookup,
    source: &'a Source,
    dim: &'a str,
    holder: Option<String>,
    lookups: u32,
}

impl<'a> Resolver<'a> {
    /// A resolver whose source stands in for any score holder.
    pub fn new(world: &'a dyn Lookup, source: &'a Source, dim: &'a str) -> Self {
        let own = source.player.and_then(|id| world.who(id));
        Self {
            holder: own.as_ref().map(holder_name),
            world,
            source,
            dim,
            lookups: 0,
        }
    }

    /// Changes who stands in for any score holder.
    pub fn for_holder(mut self, who: Option<&Target>) -> Self {
        self.holder = who.map(holder_name);
        self
    }

    /// The text with every part filled in.
    pub fn fill(&mut self, c: &Component) -> R {
        if unfilled(c) {
            self.part(c, 0)
        } else {
            Ok(c.clone())
        }
    }

    fn part(&mut self, c: &Component, depth: u32) -> R {
        if depth > DEEPEST {
            return Ok(c.clone());
        }
        let mut out = self.content(&c.content, depth + 1)?;
        for child in &c.extra {
            out.extra.push(self.part(child, depth + 1)?);
        }
        let mut style = c.style.clone();
        if let Some(HoverEvent::Text(t)) = style.hover.as_deref() {
            let tip = self.part(t, depth + 1)?;
            style.hover = Some(Box::new(HoverEvent::Text(tip)));
        }
        out.style = style.over(out.style);
        Ok(out)
    }

    fn content(&mut self, content: &Content, depth: u32) -> R {
        let content = match content {
            Content::Translate {
                key,
                args,
                fallback,
            } => Content::Translate {
                key: key.clone(),
                args: args
                    .iter()
                    .map(|a| self.part(a, depth))
                    .collect::<Result<_, _>>()?,
                fallback: fallback.clone(),
            },
            Content::Other(fields) => {
                if let Some(Tag::Compound(score)) = fields.get("score") {
                    return self.score(score);
                }
                if let Some(names) = word(fields, "selector") {
                    return self.names(names, fields, depth);
                }
                if let Some(path) = word(fields, "nbt") {
                    return self.data(path, fields, depth);
                }
                let mut fields = fields.clone();
                if let Some(spare) = fields.get("fallback").map(Component::from_nbt) {
                    let spare = self.part(&spare, depth)?;
                    fields.insert("fallback".into(), spare.to_nbt());
                }
                Content::Other(fields)
            }
            other => other.clone(),
        };
        Ok(Component {
            content,
            ..Component::default()
        })
    }

    fn score(&self, score: &Compound) -> R {
        let name = word(score, "name").unwrap_or("");
        let objective = word(score, "objective").unwrap_or("");
        let mut holder = name.to_owned();
        if let Ok(selector) = Selector::parse(name) {
            match &*self.world.find(&selector, self.source, self.dim)? {
                [] => {}
                [one] => holder = holder_name(one),
                _ => return Err(err("argument.entity.toomany")),
            }
        }
        if holder == "*"
            && let Some(own) = &self.holder
        {
            holder.clone_from(own);
        }
        let board = &self.world.state().scoreboard;
        let Some(objective) = board.objective(objective) else {
            return Ok(text(""));
        };
        let Some(score) = board.get(&holder, &objective.name) else {
            return Ok(text(""));
        };
        let format = score.format.as_ref().or(objective.format.as_ref());
        Ok(shown_score(score.value, format))
    }

    fn names(&mut self, selector: &str, fields: &Compound, depth: u32) -> R {
        let usual = || text(", ").color(NamedColor::Gray);
        let between = self.separator(fields, depth)?.unwrap_or_else(usual);
        let found = Selector::parse(selector)?;
        let found = self.world.find(&found, self.source, self.dim)?;
        let mut names = found.iter().map(|t| self.world.shown_name(t));
        if found.len() == 1 {
            return Ok(names.next().unwrap_or_default());
        }
        let mut out = text("");
        for (i, name) in names.enumerate() {
            if i > 0 {
                out.extra.push(between.clone());
            }
            out.extra.push(name);
        }
        Ok(out)
    }

    fn separator(
        &mut self,
        fields: &Compound,
        depth: u32,
    ) -> Result<Option<Component>, CommandError> {
        let own = fields.get("separator").map(Component::from_nbt);
        own.map(|s| self.part(&s, depth)).transpose()
    }

    fn data(&mut self, path: &str, fields: &Compound, depth: u32) -> R {
        if self.lookups > MOST {
            return Ok(text(""));
        }
        self.lookups += 1;
        let path = NbtPath::parse(path)?;
        let on = |key: &str| fields.get(key).and_then(Tag::as_i64).unwrap_or(0) != 0;
        let roots = self.roots(fields)?.into_iter().map(Tag::Compound);
        let found: Vec<Tag> = roots
            .flat_map(|root| path.get(&root).unwrap_or_default())
            .collect();
        let between = self.separator(fields, depth)?.unwrap_or_else(|| text(", "));
        let shown: Vec<Component> = if on("interpret") {
            let texts = found.iter().filter(|t| is_text(t)).map(Component::from_nbt);
            texts.filter_map(|t| self.part(&t, depth).ok()).collect()
        } else {
            let plain = on("plain");
            let print = |t| {
                let shown = crate::snbt::pretty(t);
                if plain { colorless(shown) } else { shown }
            };
            found.iter().map(print).collect()
        };
        let mut shown = shown.into_iter();
        let mut out = shown.next().unwrap_or_default();
        for more in shown {
            out.extra.extend([between.clone(), more]);
        }
        Ok(out)
    }

    // The compounds an NBT part looks into.
    fn roots(&self, fields: &Compound) -> Result<Vec<Compound>, CommandError> {
        let chosen = word(fields, "source");
        let place = |key: &str| {
            let wanted = chosen.is_none_or(|c| c == key);
            word(fields, key).filter(|_| wanted)
        };
        if let Some(who) = place("entity") {
            let found = self
                .world
                .find(&Selector::parse(who)?, self.source, self.dim)?;
            return Ok(found
                .iter()
                .filter_map(|t| self.world.entity_data(t))
                .collect());
        }
        if let Some(at) = place("block") {
            let at = crate::args::block_pos(at, self.source.pos, self.source.rot)?;
            return Ok(self.world.block_data(at).into_iter().collect());
        }
        let id = place("storage").map(normalize);
        Ok(id
            .map(|id| self.world.state().storage_get(&id))
            .into_iter()
            .collect())
    }
}

fn word<'t>(fields: &'t Compound, key: &str) -> Option<&'t str> {
    fields.get(key).and_then(Tag::as_str)
}

// A score in its number format.
fn shown_score(value: i32, format: Option<&ScoreNumberFormat>) -> Component {
    let plain = text(value.to_string());
    match format {
        None => plain,
        Some(ScoreNumberFormat::Blank) => text(""),
        Some(ScoreNumberFormat::Fixed(c)) => c.clone(),
        Some(ScoreNumberFormat::Styled(style)) => Component {
            style: Component::from_nbt(style).style,
            ..plain
        },
    }
}

// True for a tag that can be read as a text.
fn is_text(tag: &Tag) -> bool {
    const CONTENTS: [&str; 8] = [
        "text",
        "translate",
        "keybind",
        "score",
        "selector",
        "nbt",
        "sprite",
        "player",
    ];
    match tag {
        Tag::String(_) => true,
        Tag::List(l) => !l.is_empty() && l.iter().all(is_text),
        Tag::Compound(c) => CONTENTS.iter().any(|k| c.contains_key(*k)),
        _ => false,
    }
}

// A text without any style.
fn colorless(mut c: Component) -> Component {
    c.style = Style::default();
    c.extra = c.extra.into_iter().map(colorless).collect();
    c
}

#[cfg(test)]
#[path = "resolve_tests.rs"]
mod tests;

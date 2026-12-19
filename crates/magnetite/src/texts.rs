// Fills in the scores, names and data of texts on items, blocks and displays.

use crate::game::Game;
use magnetite_command::dispatch::CommandError;
use magnetite_command::resolve::{Lookup, Resolver, unfilled};
use magnetite_command::selector::{Facts, Selector};
use magnetite_command::state::CommandState;
use magnetite_command::{Source, Target};
use magnetite_data::entity_data::display_text_display as td;

use magnetite_inventory::stack;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::{OpenBook, SetPlayerInventory};
use magnetite_protocol::types::{ComponentValue, Filterable, ItemStack, MetaValue};
use magnetite_text::Component;

// Longest page in characters of its JSON.
const PAGE: usize = 32_767;
// Rights of signs, lecterns, displays and loot.
const MASTER: u8 = 2;

impl Lookup for Game {
    fn find(&self, s: &Selector, by: &Source, dim: &str) -> Result<Vec<Target>, CommandError> {
        s.allowed(by)?;
        let near = self.command_look(s.players_only(), &|b| s.may_match(b, by, dim));
        Ok(s.resolve(by, &near, magnetite_command::selector::fresh_seed(), self))
    }

    fn who(&self, id: i32) -> Option<Target> {
        self.command_target(id)
    }

    fn state(&self) -> &CommandState {
        self.cmd()
    }

    fn entity_data(&self, who: &Target) -> Option<Compound> {
        let mut data = self.command_nbt(who.id)?;
        let tags = self.world.cmd.tags_of(&who.uuid);
        if !tags.is_empty() {
            let tags = tags.into_iter().map(Tag::String).collect();
            data.insert("Tags".into(), Tag::List(tags));
        }
        Some(data)
    }

    fn block_data(&self, at: [i32; 3]) -> Option<Compound> {
        self.saved_block_entity(at)
    }

    fn shown_name(&self, who: &Target) -> Component {
        self.shown_name_of(who)
    }
}

impl Game {
    /// A text with its parts filled in. None when one of them is wrong.
    pub(crate) fn fill_text(&self, by: &Source, dim: u8, text: &Component) -> Option<Component> {
        let dim = crate::dimension::name(dim);
        Resolver::new(self, by, dim).fill(text).ok()
    }

    /// A text filled in for an entity. None when one of its parts is wrong.
    pub(crate) fn fill_text_for(&self, who: i32, text: &Component) -> Option<Component> {
        let by = Source::acting(&self.command_target(who)?, MASTER);
        self.fill_text(&by, self.dim_of(who), text)
    }

    /// Opens the written book in the hand of a player.
    pub(crate) fn open_book(&mut self, id: i32, hand: u8) {
        let Some((mut by, e)) = self.source_for(id).zip(self.ent(id)) else {
            return;
        };
        let mut book = crate::interact::held(e, hand);
        if stack::component(&book, "written_book_content").is_none() {
            return;
        }
        by.name = self.command_target(id).map_or(by.name, |t| t.name);
        let filled = self.fill_book(&mut book, &by, self.dim_of(id));
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        if filled {
            crate::interact::set_hand(e, hand, book.clone());
        }
        let Some(p) = e.player() else {
            return;
        };
        if filled {
            let slot = match hand {
                0 => p.inventory.selected as i32,
                _ => magnetite_inventory::menu::OFFHAND as i32,
            };
            p.link.send(&SetPlayerInventory { slot, item: book });
        }
        p.link.send(&OpenBook {
            hand: i32::from(hand),
        });
    }

    // Fills in the pages of a written book once. True when the book changed.
    fn fill_book(&self, book: &mut ItemStack, by: &Source, dim: u8) -> bool {
        let content = match stack::component(book, "written_book_content") {
            Some(ComponentValue::WrittenBook(c)) if !c.resolved => c,
            _ => return false,
        };
        let mut content = content.clone();
        let one = |page: &Component| {
            let page = self.fill_text(by, dim, page);
            let long = |p: &Component| p.to_json().to_string().encode_utf16().count() > PAGE;
            match page {
                Some(p) if long(&p) => None,
                page => Some(page),
            }
        };
        let pages: Option<Vec<_>> = content
            .pages
            .iter()
            .map(|page| {
                let raw = one(&page.raw)?.unwrap_or_else(|| page.raw.clone());
                let filtered = match &page.filtered {
                    Some(f) => Some(one(f)?.unwrap_or_else(|| f.clone())),
                    None => None,
                };
                Some(Filterable { raw, filtered })
            })
            .collect();
        // A book with a page that grew too long keeps its pages.
        if let Some(pages) = pages {
            content.pages = pages;
        }
        content.resolved = true;
        let content = ComponentValue::WrittenBook(content);
        stack::set_component(book, "written_book_content", content);
        true
    }

    /// Fills in the texts of a sign or a lectern in the active world.
    pub(crate) fn fill_block_texts(&mut self, pos: [i32; 3], by: Option<i32>) {
        let Some(mut data) = self.saved_block_entity(pos) else {
            return;
        };
        let kind = data.get("id").and_then(Tag::as_str).unwrap_or("");
        let sign = kind.ends_with("sign");
        if !sign && !kind.ends_with("lectern") {
            return;
        }
        let dim = self.dims.active;
        let mut source = Source {
            level: MASTER,
            name: if sign { "Sign" } else { "Lectern" }.into(),
            ..Source::console()
        };
        if let Some(who) = by.and_then(|id| self.command_target(id)) {
            source = Source::acting(&who, MASTER);
        }
        source.pos = pos.map(|v| f64::from(v) + 0.5);
        source.rot = [0.0; 2];
        let key = if sign {
            if !self.fill_sign(&mut data, &source, dim) {
                return;
            }
            ["front_text", "back_text"].as_slice()
        } else {
            let book = data.get("Book").and_then(Tag::as_compound);
            let Some(mut book) = book.and_then(magnetite_entity::item_from_nbt) else {
                return;
            };
            if !self.fill_book(&mut book, &source, dim) {
                return;
            }
            let book = magnetite_entity::item_to_nbt(&book);
            data.insert("Book".into(), Tag::Compound(book));
            ["Book"].as_slice()
        };
        self.change_block_entity(pos, |saved| {
            for k in key {
                if let Some(v) = data.get(*k) {
                    saved.insert((*k).to_owned(), v.clone());
                }
            }
        });
    }

    // Fills in the lines of a sign that may do so. True when a line changed.
    fn fill_sign(&self, data: &mut Compound, by: &Source, dim: u8) -> bool {
        let trusted = data.get("allow_op_features").and_then(Tag::as_i64);
        if trusted.unwrap_or(0) == 0 {
            return false;
        }
        let mut changed = false;
        for side in ["front_text", "back_text"] {
            let Some(Tag::Compound(side)) = data.get_mut(side) else {
                continue;
            };
            for lines in ["messages", "filtered_messages"] {
                let Some(Tag::List(lines)) = side.get_mut(lines) else {
                    continue;
                };
                for line in lines {
                    let text = Component::from_nbt(line);
                    if unfilled(&text)
                        && let Some(text) = self.fill_text(by, dim, &text)
                    {
                        *line = text.to_nbt();
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    /// Fills in the text of a text display that just read its data.
    pub(crate) fn fill_display(&mut self, id: i32, before: Option<Component>) {
        let index = td::DATA_TEXT_ID.index;
        let text = match self.ent(id) {
            Some(e) if e.kind.name == "minecraft:text_display" => e.meta.get(index),
            _ => return,
        };
        let Some(MetaValue::Component(text)) = text else {
            return;
        };
        if !unfilled(text) {
            return;
        }
        // A text with a wrong part leaves the old one.
        let text = self.fill_text_for(id, text).or(before);
        let text = text.unwrap_or_else(|| Component::text(""));
        if let Some(e) = self.entities.get_mut(id) {
            e.meta.set(index, MetaValue::Component(text));
        }
    }
}

#[cfg(test)]
#[path = "texts_tests.rs"]
mod tests;

#![doc = "Advancement updates and recipe book additions the bot has seen."]

use magnetite_data::packets::play;
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::{RecipeBookAdd, SelectAdvancementsTab, UpdateAdvancements};

/// What the server told about advancements and the recipe book.
#[derive(Debug, Default, Clone)]
pub struct AdvSeen {
    /// Advancement updates in order.
    pub updates: Vec<UpdateAdvancements>,
    /// Recipe book additions in order.
    pub recipes: Vec<RecipeBookAdd>,
    /// Tab selections in order.
    pub tabs: Vec<Option<String>>,
}

impl AdvSeen {
    pub(crate) fn record(&mut self, id: i32, body: &[u8]) {
        let b = &mut &body[..];
        match id {
            play::clientbound::UPDATE_ADVANCEMENTS => {
                if let Ok(p) = UpdateAdvancements::decode(b) {
                    self.updates.push(p);
                }
            }
            play::clientbound::RECIPE_BOOK_ADD => {
                if let Ok(p) = RecipeBookAdd::decode(b) {
                    self.recipes.push(p);
                }
            }
            play::clientbound::SELECT_ADVANCEMENTS_TAB => {
                if let Ok(p) = SelectAdvancementsTab::decode(b) {
                    self.tabs.push(p.tab);
                }
            }
            _ => {}
        }
    }

    /// Whether any update carries a finished advancement.
    pub fn completed(&self, id: &str) -> bool {
        self.updates.iter().any(|u| {
            u.progress
                .iter()
                .any(|(n, p)| n == id && p.criteria.iter().all(|(_, t)| t.is_some()))
        })
    }

    /// Whether any update added an advancement.
    pub fn added(&self, id: &str) -> bool {
        self.updates
            .iter()
            .any(|u| u.added.iter().any(|a| a.advancement.id == id))
    }
}

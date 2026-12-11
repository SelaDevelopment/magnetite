// Brewing recipes for the Bukkit recipe API and the Paper potion brewer.

use crate::host::GameHost;
use magnetite_inventory::recipe::Brew;
use magnetite_jvm::wire::{WireReader, WireWriter};

/// Sub operations of the brewing host call.
pub(crate) mod sub {
    pub const RESET: i32 = 0;
}

/// Kind number of a brewing recipe in recipe descriptions.
pub(crate) const KIND: i32 = 8;

/// Describes a brewing recipe like the recipe host call does, the bottle choice then the reagent.
pub(crate) fn describe(b: &Brew, w: &mut WireWriter) {
    w.int(KIND);
    crate::plugin_events::item(w, &b.output);
    w.str("").str("");
    crate::plugin_entity::ingredient(w, &b.input_choice());
    crate::plugin_entity::ingredient(w, &b.reagent);
}

impl GameHost {
    /// Handles the brewing host call.
    pub(crate) fn plugin_brewing(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        match r.int().ok_or(-1)? {
            sub::RESET => {
                // Players know recipes by their place in the list they got, so that list is kept.
                self.recipes_before
                    .lock()
                    .get_or_insert_with(magnetite_inventory::recipes);
                magnetite_inventory::recipe::reset_plugin_brewing();
                w.int(magnetite_inventory::recipes().brewing.len() as i32);
            }
            _ => return Err(-1),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_inventory::recipe::{PluginRecipe, change_plugin_recipes, recipes};
    use magnetite_inventory::stack;
    use magnetite_protocol::types::ItemStack;

    fn hex(s: &ItemStack) -> String {
        use magnetite_protocol::Encode;
        let mut b = Vec::new();
        s.encode(&mut b);
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    fn water() -> ItemStack {
        let mut s = stack::make("minecraft:potion", 1);
        magnetite_inventory::recipe::set_potion(
            &mut s,
            magnetite_data::registries::POTION
                .id("minecraft:water")
                .unwrap() as i32,
        );
        s
    }

    #[test]
    fn plugin_brews_win_and_reset_brings_vanilla_back() {
        let reagent = stack::make("minecraft:emerald", 1);
        let result = stack::make("minecraft:diamond", 2);
        assert!(recipes().brew(&water(), &reagent).is_none());
        assert!(!recipes().accepts_reagent(&reagent));
        let json = serde_json::json!({
            "type": "minecraft:brewing",
            "input": {"item": "minecraft:potion"},
            "reagent": {"item": {"magnetite:exact": [hex(&reagent)]}},
            "output": {"id": "minecraft:diamond", "count": 2, "magnetite:item": hex(&result)},
        });
        change_plugin_recipes(PluginRecipe::Set(
            "magnetite_test:emerald_brew".into(),
            json,
        ));
        let all = recipes();
        let out = all.brew(&water(), &reagent).expect("plugin brew");
        assert!(stack::same_stack(&out, &result) && out.count == 2);
        assert!(all.accepts_reagent(&reagent));
        assert!(all.contains("magnetite_test:emerald_brew"));
        let mut w = WireWriter::new();
        describe(
            all.brew_by_id("magnetite_test:emerald_brew").unwrap(),
            &mut w,
        );
        let bytes = w.finish();
        assert_eq!(WireReader::new(&bytes).int(), Some(KIND));
        // A stand ticks the plugin brew in its bottle slots.
        let mut stand = magnetite_inventory::furnace::Brewing {
            items: vec![
                water(),
                ItemStack::empty(),
                ItemStack::empty(),
                reagent.clone(),
                stack::make("minecraft:blaze_powder", 1),
            ],
            ..Default::default()
        };
        stand.tick();
        assert!(stand.brew_time > 0);
        stand.brew_time = 1;
        assert!(stand.tick().finished);
        assert!(stack::same_stack(&stand.items[0], &result));
        let host = GameHost::new(Default::default(), Default::default());
        let mut req = WireWriter::new();
        req.int(sub::RESET);
        let req = req.finish();
        let mut out = WireWriter::new();
        host.plugin_brewing(&mut WireReader::new(&req), &mut out)
            .expect("reset");
        assert!(!recipes().contains("magnetite_test:emerald_brew"));
        assert!(recipes().brew(&water(), &reagent).is_none());
        // Vanilla brewing is still there.
        let wart = stack::make("minecraft:nether_wart", 1);
        assert!(recipes().brew(&water(), &wart).is_some());
    }

    #[test]
    fn vanilla_brews_describe_their_potion_as_an_exact_bottle() {
        let all = recipes();
        let b = all
            .brewing
            .iter()
            .find(|b| b.input_potions.is_some())
            .expect("vanilla brew");
        let choice = b.input_choice();
        assert!(!choice.exact.is_empty());
        assert!(
            choice
                .exact
                .iter()
                .all(|s| magnetite_inventory::recipe::potion_of(s).is_some())
        );
        assert!(!b.plugin);
    }
}

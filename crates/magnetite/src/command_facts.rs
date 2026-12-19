// What selectors and predicates of commands ask about entities.

use crate::game::Game;
use crate::host_loot_env::{Facts as LootFacts, People, PluginEnv, Who};
use magnetite_command::Target;
use magnetite_command::advancement::Advancement;
use magnetite_command::selector::{Brief, Facts};
use magnetite_command::server::Scene;
use magnetite_data::entities as entity_types;
use magnetite_entity::LootContext;
use magnetite_entity::loot::{LootExtra, mob_env, test};
use magnetite_nbt::Compound;
use serde_json::Value;

impl Game {
    /// Entities that pass the first look of a selector.
    pub(crate) fn command_look(
        &self,
        players_only: bool,
        keep: &dyn Fn(&Brief) -> bool,
    ) -> Vec<Target> {
        let mut ids: Vec<i32> = if players_only {
            self.views.keys().copied().collect()
        } else {
            self.entities.ids()
        };
        ids.sort_unstable();
        let passes = |id: &i32| {
            let s = self.entities.published(*id)?.read();
            // Safe because commands run in the main window while no stage touches entities.
            let e = unsafe { self.entities.get_shared(*id) }?;
            Some(keep(&Brief {
                id: *id,
                uuid: e.uuid,
                kind: entity_types::by_id(s.kind).map_or("minecraft:unknown", |t| t.name),
                pos: [s.x, s.y, s.z],
                alive: s.alive,
                dim: crate::dimension::name(s.dim),
            }))
        };
        ids.into_iter()
            .filter(|id| passes(id) == Some(true))
            .filter_map(|id| self.command_target(id))
            .collect()
    }

    /// Tests a loot condition of a command in a world.
    pub(crate) fn command_condition(&self, dim: u8, condition: &Value, at: &Scene) -> bool {
        let who = |id: i32| {
            let kind = self.entities.published(id)?.read().kind;
            let kind = entity_types::by_id(kind)?.name.to_owned();
            Some(Who { id, kind })
        };
        let facts = LootFacts {
            origin: Some(at.pos),
            this: at.this.and_then(who),
            target: at.target.and_then(who),
            state: at.block.map(|p| self.bs(p)),
            ..Default::default()
        };
        let people = People::of(&facts, Some(self));
        let ctx = LootContext {
            this: people.get("this"),
            origin: facts.origin,
            world: Some(&crate::loot_world::GameWorld(self, dim)),
            ..Default::default()
        };
        let mut rng = crate::host_loot::fresh();
        let extra = LootExtra::default();
        let env = &mut PluginEnv {
            mob: &mut mob_env(&ctx, &extra, None, &mut rng),
            facts: &facts,
            people: &people,
            game: Some(self),
            dim,
            random: None,
            head: None,
        };
        test(env, condition, 0)
    }
}

impl Facts for Game {
    fn cmd(&self) -> &magnetite_command::state::CommandState {
        &self.world.cmd
    }

    fn nbt(&self, id: i32) -> Option<Compound> {
        self.command_nbt(id)
    }

    fn body(&self, t: &Target) -> [[f64; 3]; 2] {
        let Some(s) = self.entities.published(t.id) else {
            return [t.pos; 2];
        };
        let b = s.read().bbox();
        [b.min.to_array(), b.max.to_array()]
    }

    fn level(&self, player: i32) -> i32 {
        let state = self.ent(player).and_then(|e| e.player());
        state.map_or(0, |p| p.survival.xp_level)
    }

    fn earned(&self, player: i32, advancement: &Advancement, criterion: Option<&str>) -> bool {
        self.ent(player)
            .is_some_and(|e| crate::advancements::earned(e, advancement, criterion))
    }

    fn holds(&self, predicate: &str, t: &Target) -> Option<bool> {
        let condition = magnetite_command::cond::predicate(&self.world.cmd, predicate)?;
        let scene = Scene {
            this: Some(t.id),
            pos: t.pos,
            ..Default::default()
        };
        Some(self.command_condition(self.dim_of(t.id), &condition, &scene))
    }
}

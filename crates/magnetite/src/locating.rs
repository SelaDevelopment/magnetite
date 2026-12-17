use crate::game::Game;
use magnetite_entity::plugin_hooks::{self as hooks, ids};
use magnetite_world::ChunkPos;
use magnetite_worldgen::WorldGenerator;
use magnetite_worldgen::structure::StructureGenerator;

// The answer names a place.
const FOUND: u8 = 2;
// The answer changes the search.
const CHANGED: u8 = 4;

/// A search for the nearest structure.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Search {
    /// Structures to look for.
    pub names: Vec<String>,
    /// Block to start from.
    pub origin: [i32; 3],
    /// Radius in chunks.
    pub radius: i32,
    /// Whether known structures are skipped.
    pub unexplored: bool,
}

/// What plugins made of a search.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Verdict {
    /// Nothing may be found.
    Refused,
    /// A plugin chose the place.
    Found([i32; 3], String),
    /// The search to run.
    Run(Search),
}

impl Search {
    /// Asks plugins about the search. Runs on the server thread or a tile worker.
    pub(crate) fn ask(mut self) -> Verdict {
        if self.names.is_empty() {
            return Verdict::Run(self);
        }
        let asked = hooks::fire(ids::LOCATE, |p| {
            p.pos(self.origin).int(self.radius);
            p.int(i32::from(self.unexplored));
            p.int(self.names.len() as i32);
            for name in &self.names {
                p.str(name);
            }
        });
        let Some(mut a) = asked else {
            return Verdict::Run(self);
        };
        if a.cancelled() {
            return Verdict::Refused;
        }
        let place = |a: &mut hooks::Answer| Some([a.int()?, a.int()?, a.int()?]);
        if a.has(FOUND) {
            return match (place(&mut a), a.str()) {
                (Some(at), Some(name)) => Verdict::Found(at, name),
                _ => Verdict::Refused,
            };
        }
        if a.has(CHANGED)
            && let (Some(origin), Some(radius), Some(unexplored), Some(n)) =
                (place(&mut a), a.int(), a.int(), a.int())
        {
            self.origin = origin;
            self.radius = radius;
            self.unexplored = unexplored != 0;
            self.names = (0..n).map_while(|_| a.str()).collect();
        }
        Verdict::Run(self)
    }

    /// The nearest place with one of the structures whose start the check accepts.
    pub(crate) fn run(
        &self,
        generator: &WorldGenerator,
        accept: impl FnMut(&str, i32, i32) -> bool,
    ) -> Option<([i32; 3], String)> {
        let sg = StructureGenerator::new(generator);
        let y = self.origin[1];
        let (p, name) = sg.locate(&self.names, self.origin, self.radius, accept)?;
        Some(([p[0], y, p[2]], name))
    }

    /// The wanted structures that stand where the search starts.
    pub(crate) fn around(&self, generator: &WorldGenerator) -> Vec<(String, ChunkPos)> {
        let [x, y, z] = self.origin;
        StructureGenerator::new(generator)
            .starts_reaching(ChunkPos::new(x >> 4, z >> 4))
            .iter()
            .filter(|s| {
                let name = s.structure.trim_start_matches("minecraft:");
                let same = |n: &String| n.trim_start_matches("minecraft:") == name;
                self.names.iter().any(same) && s.pieces.iter().any(|p| p.bbox.is_inside(x, y, z))
            })
            .map(|s| (s.structure.clone(), s.chunk))
            .collect()
    }
}

/// The structures a name or a tag stands for.
pub(crate) fn structures_named(id: &str) -> Vec<String> {
    let Some(tag) = id.strip_prefix('#') else {
        return vec![id.to_owned()];
    };
    magnetite_data::files::list("worldgen/structure/")
        .iter()
        .filter_map(|p| p.strip_prefix("worldgen/structure/")?.strip_suffix(".json"))
        .map(|n| format!("minecraft:{n}"))
        .filter(|n| magnetite_command::cond::in_tag("worldgen/structure", tag, n))
        .collect()
}

impl Game {
    /// The nearest structure of a name or a tag.
    pub(crate) fn locate_structure(
        &self,
        id: &str,
        origin: [i32; 3],
    ) -> Option<([i32; 3], String)> {
        let search = Search {
            names: structures_named(id),
            origin,
            radius: 100,
            unexplored: false,
        };
        match search.ask() {
            Verdict::Refused => None,
            Verdict::Found(at, name) => Some((at, name)),
            Verdict::Run(search) => search.run(self.chunkgen.as_ref()?.generator(), |_, _, _| true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hooks::fake;

    fn search() -> Search {
        Search {
            names: vec!["minecraft:igloo".into()],
            origin: [1, 2, 3],
            radius: 50,
            unexplored: true,
        }
    }

    #[test]
    fn plugins_refuse_answer_and_change_a_search() {
        fake::listen();
        fake::clear_answers();
        assert_eq!(search().ask(), Verdict::Run(search()));
        fake::answer(ids::LOCATE, vec![1]);
        assert_eq!(search().ask(), Verdict::Refused);
        fake::answer_with(ids::LOCATE, FOUND, |p| {
            p.pos([7, 8, 9]).str("minecraft:fortress");
        });
        let found = Verdict::Found([7, 8, 9], "minecraft:fortress".into());
        assert_eq!(search().ask(), found);
        fake::answer_with(ids::LOCATE, CHANGED, |p| {
            p.pos([4, 5, 6])
                .int(9)
                .int(0)
                .int(1)
                .str("minecraft:shipwreck");
        });
        let changed = Search {
            names: vec!["minecraft:shipwreck".into()],
            origin: [4, 5, 6],
            radius: 9,
            unexplored: false,
        };
        assert_eq!(search().ask(), Verdict::Run(changed));
        fake::clear_answers();
    }
}

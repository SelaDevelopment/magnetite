// Triggers that need the world after the commit phase.

use super::{Arg, ItemF};
use crate::game::{Game, GameEntity};
use magnetite_block::Audience;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::{Aabb, Thing, ThingKind};

impl Game {
    /// Queues enter_block for the blocks a player stands in.
    pub(crate) fn adv_inside(&mut self, id: i32) {
        let Some(e) = self.entities.get(id) else {
            return;
        };
        let b = e.bbox();
        let (lo, hi) = (
            [b.min.x + 1.0e-5, b.min.y + 1.0e-5, b.min.z + 1.0e-5],
            [b.max.x - 1.0e-5, b.max.y - 1.0e-5, b.max.z - 1.0e-5],
        );
        let mut events = Vec::new();
        for x in lo[0].floor() as i32..=hi[0].floor() as i32 {
            for y in lo[1].floor() as i32..=hi[1].floor() as i32 {
                for z in lo[2].floor() as i32..=hi[2].floor() as i32 {
                    let Some(state) = self.cmd_block([x, y, z]) else {
                        continue;
                    };
                    if magnetite_data::blocks::is_air_state(state) {
                        continue;
                    }
                    events.push(super::Event {
                        trigger: "minecraft:enter_block",
                        args: vec![
                            (
                                "blocks",
                                Arg::Str(magnetite_block::state::name(state).to_owned()),
                            ),
                            (
                                "state",
                                Arg::Loc(super::LocF {
                                    pos: [x, y, z],
                                    state,
                                    tool: None,
                                }),
                            ),
                        ],
                    });
                }
            }
        }
        if let Some(a) = self.adv_state(id) {
            a.pending.extend(events);
        }
    }

    /// Delivers a trigger a block of the active world asked for.
    pub(crate) fn block_trigger(&mut self, t: crate::blocks::BlockTrigger) {
        let (who, trigger, args) = t;
        match who {
            Audience::Player(id) => self.adv_trigger(id, trigger, args),
            Audience::Area(area) => {
                for id in self.players_touching(&area) {
                    self.adv_trigger(id, trigger, args.clone());
                }
            }
        }
    }

    // The players of the active world in an area. Spectators do not count.
    fn players_touching(&self, area: &Aabb) -> Vec<i32> {
        let inside = |id: &i32| {
            self.adv_peek(*id)
                .is_some_and(|p| !crate::survival::is_spectator(p) && p.bbox().intersects(area))
        };
        let ids = self.world_views().map(|(id, _)| *id);
        ids.filter(inside).collect()
    }

    /// A channeling trident hit.
    pub(crate) fn channel(&mut self, pos: magnetite_entity::Vec3, owner: i32) {
        if !self.world.weather.is_thundering() {
            return;
        }
        let top = self.motion_blocking_y(pos.x.floor() as i32, pos.z.floor() as i32);
        if pos.y < f64::from(top) - 1.0 {
            return;
        }
        let bolt = self.spawn_kind(
            "minecraft:lightning_bolt",
            pos.to_array(),
            SpawnReason::Enchantment,
        );
        if let Some(id) = bolt
            && let Some(Thing {
                owner: o,
                owner_is_player,
                ..
            }) = self.entities.get_mut(id).and_then(|e| e.thing_mut())
        {
            *o = Some(owner);
            *owner_is_player = true;
        }
    }

    /// A bolt finished.
    pub(crate) fn lightning_end(&mut self, bolt: i32, pos: magnetite_entity::Vec3) {
        const TRIGGER: &str = "minecraft:lightning_strike";
        let near = |id: &i32| {
            self.adv_peek(*id).is_some_and(|e| {
                e.pos.distance_sqr(pos) < 256.0 * 256.0 && super::listens(e, TRIGGER)
            })
        };
        let players = self.world_views().map(|(id, _)| *id);
        let players: Vec<i32> = players.filter(near).collect();
        if players.is_empty() {
            return;
        }
        let struck = self.adv_peek(bolt).and_then(|e| e.thing());
        let struck = struck.map_or_else(Vec::new, |t| t.api.struck.clone());
        let area = Aabb::new(
            pos - magnetite_entity::Vec3::new(15.0, 15.0, 15.0),
            pos + magnetite_entity::Vec3::new(15.0, 21.0, 15.0),
        );
        let mut around = self.ids_in(&area);
        around.retain(|id| {
            let sees = |e: &GameEntity| e.is_alive() && e.bbox().intersects(&area);
            *id != bolt && !struck.contains(id) && self.adv_peek(*id).is_some_and(sees)
        });
        for p in players {
            self.adv_trigger(
                p,
                TRIGGER,
                vec![
                    ("lightning", magnetite_entity::TArg::Ent(bolt)),
                    ("bystander", magnetite_entity::TArg::Ents(around.clone())),
                ],
            );
        }
    }

    /// Fires summoned_entity for the players near a new golem or boss of the active world.
    pub(crate) fn summoned_near(&mut self, entity: i32, range: f64) {
        let Some(e) = self.adv_peek(entity) else {
            return;
        };
        let near = self.players_touching(&e.bbox().inflate(range, range, range));
        self.summoned_for(entity, &near);
    }

    /// Fires summoned_entity for some players.
    pub(crate) fn summoned_for(&mut self, entity: i32, players: &[i32]) {
        for &p in players {
            self.adv_trigger(
                p,
                "minecraft:summoned_entity",
                vec![("entity", magnetite_entity::TArg::Ent(entity))],
            );
        }
    }

    /// Checks an arrow hit of a player for a kill and fires killed_by_arrow.
    pub(crate) fn arrow_hit(&mut self, arrow: i32, owner: i32, victim: i32) {
        let dead = self.entities.get(victim).is_none_or(|e| !e.is_alive());
        let Some(Thing {
            kind: ThingKind::Arrow { weapon, killed, .. },
            ..
        }) = self.entities.get_mut(arrow).and_then(|a| a.thing_mut())
        else {
            return;
        };
        let weapon = weapon.clone();
        let victims = match killed {
            Some(list) => {
                if dead {
                    list.push(victim);
                }
                list.clone()
            }
            None if dead => vec![victim],
            None => return,
        };
        let mut kinds: Vec<&'static str> = victims
            .iter()
            .filter_map(|v| self.entities.get(*v).map(|e| e.kind.name))
            .collect();
        kinds.sort_unstable();
        kinds.dedup();
        let unique = kinds.len() as f64;
        let Some(p) = self.entities.get_mut(owner) else {
            return;
        };
        super::fire(p, "minecraft:killed_by_arrow", || {
            let mut args = vec![
                ("victims", Arg::EntIds(victims)),
                ("unique_entity_types", Arg::Num(unique)),
            ];
            if let Some(w) = &weapon {
                args.push(("fired_from_weapon", Arg::Item(ItemF::of(w))));
            }
            args
        });
    }
}

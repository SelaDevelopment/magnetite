// Triggers that need the world after the commit phase, such as kills by arrows.

use super::{Arg, ItemF};
use crate::game::Game;
use magnetite_entity::{Thing, ThingKind};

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
                                "block",
                                Arg::Str(magnetite_block::state::name(state).to_owned()),
                            ),
                            (
                                "block_state",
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

    /// Delivers a trigger a block asked for to its player or the players near a point.
    pub(crate) fn block_trigger(&mut self, t: crate::blocks::BlockTrigger) {
        let (player, at, half, trigger, args) = t;
        if player >= 0 {
            self.adv_trigger(player, trigger, args);
            return;
        }
        let near: Vec<i32> = self
            .views
            .keys()
            .copied()
            .filter(|id| {
                self.entities.get(*id).is_some_and(|p| {
                    (p.pos.x - at[0]).abs() <= half
                        && (p.pos.y - at[1]).abs() <= half
                        && (p.pos.z - at[2]).abs() <= half
                })
            })
            .collect();
        for p in near {
            self.adv_trigger(p, trigger, args.clone());
        }
    }

    /// Fires the kill triggers for a kill by a projectile or another indirect hit.
    pub(crate) fn killed_by_player_hit(
        &mut self,
        player: i32,
        victim: i32,
        src: &magnetite_entity::DamageSource,
    ) {
        let Some(v) = self.entities.get(victim) else {
            return;
        };
        let victim_f = super::EntF::of(v);
        let kind = crate::survival::info::damage_info(src.kind).name.clone();
        let direct = if src.is("minecraft:is_projectile") {
            None
        } else {
            src.attacker
        };
        let Some(p) = self.entities.get_mut(player) else {
            return;
        };
        for trigger in [
            "minecraft:player_killed_entity",
            "minecraft:kill_mob_near_sculk_catalyst",
        ] {
            super::fire(p, trigger, || {
                vec![
                    ("entity", Arg::Entity(victim_f.clone())),
                    (
                        "killing_blow",
                        Arg::Dmg(super::DmgF {
                            kind: kind.clone(),
                            source: Some(player),
                            direct,
                            ..Default::default()
                        }),
                    ),
                ]
            });
        }
    }

    /// A channeling trident hit, a thunderstorm answers with a bolt owned by the thrower.
    pub(crate) fn channel(&mut self, pos: magnetite_entity::Vec3, owner: i32) {
        if !self.world.weather.is_thundering() {
            return;
        }
        let top = self.motion_blocking_y(pos.x.floor() as i32, pos.z.floor() as i32);
        if pos.y < f64::from(top) - 1.0 {
            return;
        }
        self.world_events.bolt_cause = Some(crate::world_events::lightning_cause::ENCHANTMENT);
        let bolt = self.summon("minecraft:lightning_bolt", pos.to_array());
        self.world_events.bolt_cause = None;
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

    /// A bolt finished, players within 256 blocks learn about it and who stood around.
    pub(crate) fn lightning_end(&mut self, bolt: i32, pos: magnetite_entity::Vec3) {
        let Some(dim) = self.entities.get(bolt).map(|e| e.dim) else {
            return;
        };
        let hit = |p: magnetite_entity::Vec3| {
            (p.x - pos.x).abs() <= 3.0 && (p.y - pos.y).abs() <= 9.0 && (p.z - pos.z).abs() <= 3.0
        };
        let around: Vec<i32> = self
            .entities
            .ids()
            .into_iter()
            .filter(|id| {
                *id != bolt
                    && self.entities.get(*id).is_some_and(|e| {
                        e.dim == dim
                            && e.is_alive()
                            && (e.pos.x - pos.x).abs() <= 15.0
                            && (e.pos.y - pos.y).abs() <= 21.0
                            && (e.pos.z - pos.z).abs() <= 15.0
                            && !hit(e.pos)
                    })
            })
            .collect();
        let players: Vec<i32> = self
            .views
            .keys()
            .copied()
            .filter(|id| {
                self.entities
                    .get(*id)
                    .is_some_and(|e| e.dim == dim && e.pos.distance_sqr(pos) < 256.0 * 256.0)
            })
            .collect();
        for p in players {
            self.adv_trigger(
                p,
                "minecraft:lightning_strike",
                vec![
                    ("lightning", magnetite_entity::TArg::Ent(bolt)),
                    ("bystander", magnetite_entity::TArg::Ents(around.clone())),
                ],
            );
        }
    }

    /// Fires summoned_entity for players near a new golem or boss.
    pub(crate) fn summoned_near(&mut self, entity: i32, range: f64) {
        let Some(at) = self.entities.get(entity).map(|e| (e.pos, e.dim)) else {
            return;
        };
        let near: Vec<i32> = self
            .views
            .keys()
            .copied()
            .filter(|id| {
                self.entities.get(*id).is_some_and(|p| {
                    p.dim == at.1
                        && (p.pos.x - at.0.x).abs() <= range
                        && (p.pos.y - at.0.y).abs() <= range
                        && (p.pos.z - at.0.z).abs() <= range
                })
            })
            .collect();
        for p in near {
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

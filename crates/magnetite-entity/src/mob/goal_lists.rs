// The goals each mob type starts with.

use super::super::bee_goals::BeeGoal;
use super::super::cat_rest::CatGoal;
use super::super::crossbow::CrossbowAttack;
use super::super::dolphin::DolphinGoal;
use super::super::feud_goals::FeudGoal;
use super::super::fox_hunt::FoxGoal;
use super::super::frog_acts::FrogGoal;
use super::super::goat::GoatGoal;
use super::super::golem_walks::GolemWalk;
use super::super::herd::HerdGoal;
use super::super::idle::{self, Eyes, IdleGoal, Pace};
use super::super::lava_walk::LavaWalk;
use super::super::panda;
use super::super::pets::PetGoal;
use super::super::sky::SkyGoal;
use super::super::spells::{BLIND, FANGS, MIRROR, SUMMON_VEX, SpellGoal, WOLOLO};
use super::super::squid::SquidGoal;
use super::super::sun::SunGoal;
use super::super::swim::SwimGoal;
use super::super::targets::{AXOLOTL, Hunt, IRON_GOLEM, Prey, Side, TargetGoal, When};
use super::super::village_walk::BreakDoor;
use super::super::{Species, avoid, raider, tempt};
use super::*;

fn stroll_every(speed: f64, interval: i32, land: bool) -> Kind {
    Kind::Stroll {
        speed,
        interval,
        wanted: Vec3::ZERO,
        land,
    }
}

fn wander(pace: &'static Pace) -> Kind {
    Kind::Idle(IdleGoal::wander(pace))
}

fn glance(eyes: &'static [Eyes]) -> Kind {
    Kind::Idle(IdleGoal::look(eyes))
}

fn court(speed: f64, close: i32) -> Kind {
    Kind::Idle(IdleGoal::court(speed, close))
}

fn follow(speed: f64) -> Kind {
    Kind::Idle(IdleGoal::follow(speed))
}

fn stroll(speed: f64) -> Kind {
    stroll_every(speed, 120, true)
}

// A walk that may go through water.
fn stroll_anywhere(speed: f64) -> Kind {
    stroll_every(speed, 120, false)
}

fn gaze(gaze: Gaze, range: f64, probability: f32) -> Kind {
    Kind::LookAtPlayer {
        range,
        probability,
        target: None,
        look_time: 0,
        gaze,
    }
}

fn look_often(range: f64, probability: f32) -> Kind {
    gaze(Gaze::Players, range, probability)
}

fn look_at_mobs(range: f64) -> Kind {
    gaze(Gaze::Mobs, range, 0.02)
}

fn look(range: f64) -> Kind {
    look_often(range, 0.02)
}

fn around() -> Kind {
    Kind::LookAround {
        rel_x: 0.0,
        rel_z: 0.0,
        look_time: 0,
    }
}

/// Loads and fires the crossbow in the main hand of a pillager or piglin.
fn crossbow() -> Kind {
    Kind::Crossbow(CrossbowAttack::new())
}

fn melee_every(speed: f64, follow_unseen: bool, interval: i32) -> Kind {
    Kind::Melee {
        speed,
        follow_unseen,
        interval,
        next_attack: 0,
        recalc: 0,
        pathed: Vec3::ZERO,
        last_check: 0,
        path: None,
    }
}

fn melee(speed: f64, follow_unseen: bool) -> Kind {
    melee_every(speed, follow_unseen, 20)
}

fn panic(speed: f64) -> Kind {
    Kind::Panic {
        speed,
        target: Vec3::ZERO,
        left: 0,
    }
}

fn breed(speed: f64) -> Kind {
    Kind::Breed {
        partner: None,
        time: 0,
        speed,
    }
}

fn parent(speed: f64) -> Kind {
    Kind::FollowParent {
        parent: None,
        delay: 0,
        speed,
    }
}

fn bow(speed: f64, interval: i32, radius: f64) -> Kind {
    Kind::Bow {
        speed,
        interval,
        radius_sqr: radius * radius,
        attack_time: -1,
        see_time: 0,
        draw: 0,
    }
}

fn swim_on(speed: f64) -> Kind {
    Kind::Swim(SwimGoal::stroll(speed))
}

// The nearest player it sees.
fn players() -> Kind {
    Kind::Target {
        interval: 10,
        must_see: true,
        unseen: 0,
    }
}

fn hunt(h: Hunt) -> Kind {
    Kind::Seek(TargetGoal::Nearest(h))
}

fn nearest(prey: Prey, must_see: bool) -> Kind {
    hunt(Hunt::new(prey, 10, must_see))
}

fn for_owner(side: Side) -> Kind {
    Kind::Seek(TargetGoal::for_owner(side))
}

// Goals that walk and look.
const BOTH: u8 = MOVE | LOOK;

const SKELETONS: [&str; 5] = [
    "minecraft:skeleton",
    "minecraft:stray",
    "minecraft:bogged",
    "minecraft:parched",
    "minecraft:wither_skeleton",
];

const ZOMBIES: [&str; 5] = [
    "minecraft:zombie",
    "minecraft:husk",
    "minecraft:drowned",
    "minecraft:zombie_villager",
    "minecraft:frostbite",
];

const ILLAGERS: [&str; 4] = [
    "minecraft:evoker",
    "minecraft:illusioner",
    "minecraft:pillager",
    "minecraft:vindicator",
];

impl GoalSelector {
    /// Goals of a species with their vanilla priorities.
    pub fn for_species(species: Species, name: &str) -> Self {
        let mut s = Self::default();
        // The goals every raider shares come before its own.
        for (priority, flags, goal) in raider::goals_for(name) {
            s.add(priority, flags, Kind::Raider(goal));
        }
        let listed = s.special(name)
            || s.zombies(name)
            || s.tame_mobs(name)
            || s.farm_animals(name)
            || s.wild_animals(name)
            || s.golems(name)
            || s.mounts(name)
            || s.monsters(name)
            || s.illagers(name)
            || s.casters(name)
            || s.swimmers(name)
            || s.flyers(name);
        if !listed {
            s.others(species, name);
        }
        for (priority, goal) in tempt::goals_for(name) {
            s.add(priority, BOTH, Kind::Tempt(goal));
        }
        for (priority, goal) in avoid::goals_for(name) {
            s.add(priority, MOVE, Kind::Avoid(goal));
        }
        if name == "vindicator" {
            s.add(2, MOVE, Kind::BreakDoor(BreakDoor::in_raids()));
        }
        // Goals that change blocks.
        for (priority, walks, jumps, goal) in super::super::grief::goals_for(name) {
            let flags = if walks { MOVE } else { 0 } | if jumps { JUMP } else { 0 };
            s.add(priority, flags, Kind::Grief(goal));
        }
        for (priority, flags, goal) in super::super::loot_goals::goals_for(name) {
            s.add(priority, flags, Kind::Loot(goal));
        }
        s
    }

    // Mobs with goals of their own or none at all.
    fn special(&mut self, name: &str) -> bool {
        match name {
            "turtle" => self.turtle(),
            "wandering_trader" => self.trader(),
            "happy_ghast" => self.ghast_goals(),
            // Giants just stand there.
            "giant" => {}
            // The copper golem brain carries items and strolls.
            "copper_golem" => {
                self.add(0, JUMP, Kind::Float);
                self.add(1, MOVE, panic(1.5));
                self.add(6, LOOK, look(6.0));
            }
            // The sniffer brain does the rest.
            "sniffer" => {
                self.add(0, JUMP, Kind::Float);
                self.add(1, MOVE, panic(2.0));
                self.add(2, BOTH, court(1.0, 2));
            }
            _ => return false,
        }
        true
    }

    // Every zombie type runs the goals of a zombie with its own behaviour.
    fn zombies(&mut self, name: &str) -> bool {
        use super::super::grief::GriefGoal;
        if name != "zombified_piglin" && !ZOMBIES.iter().any(|z| z.ends_with(&format!(":{name}"))) {
            return false;
        }
        self.add(4, MOVE | JUMP, Kind::Grief(GriefGoal::break_eggs()));
        self.add(8, LOOK, look(8.0));
        self.add(8, BOTH, around());
        match name {
            // Frostbites throw ice balls until they close in.
            "frostbite" => {
                use super::super::frostbite::{MAX_RANGED_DISTANCE, MELEE_INTERVAL};
                let throw = SpellGoal::ranged_zombie(1.0, MAX_RANGED_DISTANCE);
                self.add(1, BOTH, Kind::Spell(throw));
                self.add(2, BOTH, melee_every(1.0, false, MELEE_INTERVAL));
                self.add(3, MOVE, stroll_anywhere(1.0));
            }
            "drowned" => {
                let throw = Kind::Bow {
                    speed: 1.0,
                    interval: 40,
                    radius_sqr: 400.0,
                    attack_time: -1,
                    see_time: 0,
                    draw: 0,
                };
                self.add(2, BOTH, throw);
                self.add(2, BOTH, melee(1.0, false));
                for (priority, flags, goal) in super::super::drowned::DrownedGoal::all() {
                    self.add(priority, flags, Kind::Drowned(goal));
                }
            }
            "zombified_piglin" => {
                self.add(1, BOTH, Kind::Spear(Default::default()));
                self.add(2, BOTH, melee(1.0, false));
                self.add(7, MOVE, stroll(1.0));
            }
            _ => {
                self.add(2, BOTH, Kind::Spear(Default::default()));
                self.add(3, BOTH, melee(1.0, false));
                self.add(6, MOVE, Kind::Village(Default::default()));
                self.add(7, MOVE, stroll(1.0));
            }
        }
        self.add(1, TARGET, revenge());
        if name == "zombified_piglin" {
            self.add_anger(2, 3, true);
            return true;
        }
        self.add(2, TARGET, players());
        self.add(3, TARGET, nearest(Prey::Villager, false));
        self.add(3, TARGET, nearest(IRON_GOLEM, true));
        if name == "drowned" {
            self.add(3, TARGET, nearest(AXOLOTL, true));
        }
        self.add(5, TARGET, nearest(Prey::BabyTurtle, true));
        true
    }

    // Wolves and cats and parrots.
    fn tame_mobs(&mut self, name: &str) -> bool {
        let wild = |prey: Prey| hunt(Hunt::new(prey, 10, false).when(When::Wild));
        match name {
            "wolf" => {
                self.add(1, JUMP, Kind::Float);
                self.add(1, MOVE, panic(1.5));
                self.add(2, JUMP | MOVE, Kind::Pet(PetGoal::Sit));
                self.add(4, JUMP | MOVE, Kind::Leap { up: 0.4 });
                self.add(5, BOTH, melee(1.0, true));
                self.add(6, BOTH, Kind::Pet(PetGoal::follow(10.0, 2.0)));
                self.add(7, BOTH, breed(1.0));
                self.add(8, MOVE, stroll(1.0));
                self.add(9, LOOK, Kind::Pet(PetGoal::beg()));
                self.add(10, LOOK, look(8.0));
                self.add(10, BOTH, around());
                self.add(1, TARGET, for_owner(Side::Defend));
                self.add(2, TARGET, for_owner(Side::Attack));
                self.add(3, TARGET, revenge());
                let prey = &["minecraft:sheep", "minecraft:rabbit", "minecraft:fox"];
                self.add(5, TARGET, wild(Prey::Kinds(prey)));
                self.add(6, TARGET, wild(Prey::BabyTurtle));
                self.add(7, TARGET, nearest(Prey::Kinds(&SKELETONS), false));
                self.add_anger(4, 8, true);
            }
            "cat" => {
                self.add(1, JUMP, Kind::Float);
                self.add(1, MOVE, panic(1.5));
                self.add(2, JUMP | MOVE, Kind::Pet(PetGoal::Sit));
                self.add(3, 0, Kind::Cat(CatGoal::relax()));
                self.add(5, JUMP | MOVE, Kind::Cat(CatGoal::lie()));
                self.add(6, BOTH, Kind::Pet(PetGoal::follow(10.0, 5.0)));
                self.add(7, JUMP | MOVE, Kind::Cat(CatGoal::sit()));
                self.add(8, JUMP | MOVE, Kind::Leap { up: 0.3 });
                self.add(9, BOTH, Kind::Pet(PetGoal::stalk()));
                self.add(10, BOTH, breed(0.8));
                self.add(11, MOVE, stroll(0.8));
                self.add(12, LOOK, look(10.0));
                self.add(1, TARGET, wild(Prey::Kinds(&["minecraft:rabbit"])));
                self.add(1, TARGET, wild(Prey::BabyTurtle));
            }
            "parrot" => {
                self.add(0, MOVE, panic(1.25));
                self.add(0, JUMP, Kind::Float);
                self.add(1, LOOK, look(8.0));
                self.add(2, JUMP | MOVE, Kind::Pet(PetGoal::Sit));
                self.add(2, BOTH, Kind::Pet(PetGoal::follow(5.0, 1.0)));
                self.add(2, MOVE, stroll(1.0));
                self.add(3, 0, Kind::Herd(HerdGoal::Shoulder));
                self.add(3, BOTH, Kind::Herd(HerdGoal::follow_mob()));
            }
            _ => return false,
        }
        true
    }

    fn farm_animals(&mut self, name: &str) -> bool {
        // Speeds of panic and of the walk after a parent.
        let (flee, after) = match name {
            "chicken" => (1.4, 1.1),
            "cow" | "mooshroom" => (2.0, 1.25),
            "pig" | "sheep" => (1.25, 1.1),
            _ => return false,
        };
        // Pigs breed later and sheep graze before they stroll.
        let late = i32::from(name == "pig");
        let last = i32::from(matches!(name, "sheep" | "pig"));
        self.add(0, JUMP, Kind::Float);
        self.add(1, MOVE, panic(flee));
        self.add(2 + late, BOTH, breed(1.0));
        self.add(4 + late, 0, parent(after));
        if name == "sheep" {
            self.add(5, BOTH | JUMP, Kind::EatBlock { timer: 0 });
        }
        self.add(5 + last, MOVE, stroll(1.0));
        self.add(6 + last, LOOK, look(6.0));
        self.add(7 + last, BOTH, around());
        true
    }

    fn wild_animals(&mut self, name: &str) -> bool {
        match name {
            "ocelot" => {
                self.add(1, JUMP, Kind::Float);
                self.add(7, JUMP | MOVE, Kind::Leap { up: 0.3 });
                self.add(8, BOTH, Kind::Pet(PetGoal::stalk()));
                self.add(9, BOTH, breed(0.8));
                self.add(10, MOVE, stroll(0.8));
                self.add(11, LOOK, look(10.0));
                let chicken = Prey::Kinds(&["minecraft:chicken"]);
                self.add(1, TARGET, nearest(chicken, false));
                self.add(1, TARGET, nearest(Prey::BabyTurtle, false));
            }
            "fox" => {
                self.add(0, JUMP, Kind::Float);
                self.add(0, JUMP, Kind::Snow);
                self.add(1, BOTH | JUMP, Kind::Fox(FoxGoal::Faceplant { ticks: 0 }));
                self.add(2, MOVE, panic(2.2));
                self.add(3, BOTH, breed(1.0));
                self.add(5, BOTH, Kind::Fox(FoxGoal::Stalk));
                self.add(6, MOVE | JUMP, Kind::Fox(FoxGoal::Pounce));
                self.add(6, MOVE, Kind::Fox(FoxGoal::shelter()));
                self.add(7, BOTH, melee(1.2000000476837158, true));
                self.add(7, BOTH | JUMP, Kind::Sleep(Default::default()));
                self.add(8, 0, parent(1.25));
                self.add(9, MOVE, Kind::Fox(FoxGoal::Stroll { to: None }));
                self.add(10, JUMP | MOVE, Kind::Leap { up: 0.4 });
                self.add(11, MOVE, stroll(1.0));
                self.add(12, LOOK, look(24.0));
                self.add(13, BOTH, Kind::Perch(Default::default()));
                self.add(3, TARGET, Kind::Seek(TargetGoal::for_owner(Side::Trusted)));
                let small = Prey::Kinds(&["minecraft:chicken", "minecraft:rabbit"]);
                self.add(4, TARGET, hunt(Hunt::new(small, 10, false)));
                self.add(4, TARGET, hunt(Hunt::new(Prey::BabyTurtle, 10, false)));
                let fish = Prey::Kinds(&[
                    "minecraft:cod",
                    "minecraft:salmon",
                    "minecraft:tropical_fish",
                ]);
                self.add(6, TARGET, hunt(Hunt::new(fish, 20, false)));
            }
            "rabbit" => {
                self.add(1, JUMP, Kind::Float);
                self.add(1, JUMP, Kind::Snow);
                self.add(1, MOVE, panic(2.2));
                self.add(2, BOTH, breed(0.8));
                self.add(6, MOVE, stroll(0.6));
                self.add(11, LOOK, look(10.0));
            }
            "panda" => {
                self.add(0, JUMP, Kind::Float);
                self.add(2, MOVE, panic(2.0));
                self.add(2, BOTH, breed(1.0));
                self.add(3, BOTH, melee(1.2, true));
                self.add(9, LOOK, look(6.0));
                self.add(10, BOTH, around());
                self.add(13, 0, parent(1.25));
                self.add(14, MOVE, stroll(1.0));
                for (priority, flags, goal) in panda::GOALS {
                    self.add(priority, flags, Kind::Panda(goal));
                }
                self.add(1, TARGET, revenge());
            }
            "polar_bear" => {
                self.add(0, JUMP, Kind::Float);
                self.add(1, BOTH, melee(1.25, true));
                self.add(1, MOVE, panic(2.0));
                self.add(4, 0, parent(1.25));
                self.add(5, MOVE, stroll_every(1.0, 120, false));
                self.add(6, LOOK, look(6.0));
                self.add(7, BOTH, around());
                self.add(1, TARGET, revenge());
                let cubs = Hunt::new(Prey::Player, 20, true).when(When::Young);
                self.add(2, TARGET, hunt(cubs.reach(0.5)));
                let fox = Hunt::new(Prey::Kinds(&["minecraft:fox"]), 10, true);
                self.add(4, TARGET, hunt(fox.when(When::Grown)));
                self.add_anger(3, 5, false);
            }
            "goat" => {
                self.add(0, JUMP, Kind::Float);
                self.add(1, MOVE, panic(2.0));
                self.add(2, BOTH, Kind::Goat(GoatGoal::ram()));
                self.add(3, BOTH, court(1.0, 2));
                self.add(4, BOTH | JUMP, Kind::Goat(GoatGoal::leap()));
                self.add(5, MOVE, follow(1.25));
                self.add(6, MOVE, wander(&idle::GOAT));
                self.add(7, LOOK, glance(&idle::PLAYERS));
            }
            "strider" => {
                // Striders stand on lava instead of swimming.
                self.add(1, MOVE, panic(1.65));
                self.add(2, BOTH, breed(1.0));
                self.add(4, JUMP | MOVE, Kind::Lava(LavaWalk::default()));
                self.add(5, 0, parent(1.0));
                self.add(7, MOVE, stroll_every(1.0, 60, false));
                self.add(8, LOOK, look(8.0));
                self.add(8, BOTH, around());
                let kin = gaze(Gaze::Only("minecraft:strider"), 8.0, 0.02);
                self.add(9, LOOK, kin);
            }
            "armadillo" => {
                self.add(0, JUMP, Kind::Float);
                self.add(1, MOVE, panic(2.0));
                self.add(2, BOTH, court(1.0, 1));
                self.add(5, MOVE, follow(1.25));
                self.add(6, MOVE, wander(&idle::ARMADILLO));
                self.add(7, LOOK, glance(&idle::CURIOUS));
            }
            "frog" => {
                self.add(1, MOVE, panic(2.0));
                self.add(1, TARGET, Kind::Frog(FrogGoal::Prey { next: 0 }));
                self.add(2, BOTH, Kind::Frog(FrogGoal::tongue()));
                self.add(3, BOTH, Kind::FindShore(Default::default()));
                self.add(3, BOTH, court(1.0, 2));
                self.add(5, BOTH | JUMP, Kind::Goat(GoatGoal::frog_leap()));
                self.add(6, MOVE, Kind::Frog(FrogGoal::land()));
                self.add(7, MOVE, Kind::Frog(FrogGoal::idle()));
                self.add(8, LOOK, glance(&idle::PLAYERS));
            }
            _ => return false,
        }
        true
    }

    fn golems(&mut self, name: &str) -> bool {
        match name {
            "iron_golem" => {
                self.add(1, BOTH, melee(1.0, true));
                self.add(2, MOVE, Kind::Golem(GolemWalk::to_target()));
                self.add(2, MOVE, Kind::Golem(GolemWalk::home()));
                self.add(4, MOVE, Kind::Golem(GolemWalk::village()));
                let flower = Kind::OfferFlower {
                    timer: 0,
                    gift: None,
                };
                self.add(5, BOTH, flower);
                self.add(7, LOOK, look(6.0));
                self.add(8, BOTH, around());
                let village = TargetGoal::Village { found: None };
                self.add(1, TARGET, Kind::Seek(village));
                self.add(2, TARGET, revenge());
                self.add(3, TARGET, hunt(Hunt::new(Prey::Enemy(false), 5, false)));
                self.add_anger(3, 4, false);
            }
            "snow_golem" => {
                self.add(1, BOTH, bow(1.25, 20, 10.0));
                self.add(2, MOVE, stroll(1.0));
                self.add(3, LOOK, look(6.0));
                self.add(4, BOTH, around());
                self.add(1, TARGET, nearest(Prey::Enemy(true), true));
            }
            _ => return false,
        }
        true
    }

    // Horses and what is ridden like them.
    fn mounts(&mut self, name: &str) -> bool {
        match name {
            "horse" | "donkey" | "mule" | "zombie_horse" => {
                self.add(0, JUMP, Kind::Float);
                if name != "zombie_horse" {
                    self.add(1, MOVE, panic(1.2));
                }
                self.add(1, MOVE, Kind::Wild(Wild::default()));
                self.add(2, BOTH, breed(1.0));
                self.add(4, 0, parent(1.0));
            }
            "skeleton_horse" => {
                self.add(1, MOVE, Kind::Wild(Wild::default()));
                self.add(2, BOTH, breed(1.0));
                self.add(4, 0, parent(1.0));
            }
            // The brain of a camel walks faster.
            "camel" | "camel_husk" => {
                self.add(0, JUMP, Kind::Float);
                self.add(1, MOVE, panic(4.0));
                self.add(2, BOTH, court(1.0, 2));
                self.add(4, MOVE, follow(2.5));
                self.add(6, MOVE, wander(&idle::CAMEL));
                self.add(7, LOOK, glance(&idle::CURIOUS));
                return true;
            }
            "llama" | "trader_llama" => {
                // A trader llama runs at the first hit.
                let trader = name == "trader_llama";
                self.add(0, JUMP, Kind::Float);
                self.add(1, MOVE, Kind::Wild(Wild::default()));
                self.add(2, MOVE, Kind::Herd(HerdGoal::caravan()));
                let spit = SpellGoal::ranged(1.25, 40, 40, 20.0);
                self.add(3, BOTH, Kind::Spell(spit));
                self.add(3, MOVE, panic(1.2));
                self.add(4, BOTH, breed(1.0));
                self.add(6, 0, parent(1.0));
                self.add(7, MOVE, stroll(0.7));
                self.add(8, LOOK, look(6.0));
                self.add(9, BOTH, around());
                self.add(1, TARGET, revenge());
                let wolf = Hunt::new(Prey::WildWolf, 16, false).reach(0.25);
                self.add(2, TARGET, hunt(wolf));
                if trader {
                    self.add(1, MOVE, panic(2.0));
                    self.add(1, TARGET, for_owner(Side::Trader));
                    self.add(2, TARGET, nearest(Prey::Kinds(&ZOMBIES), true));
                    self.add(2, TARGET, nearest(Prey::Kinds(&ILLAGERS), true));
                }
                return true;
            }
            _ => return false,
        }
        self.add(6, MOVE, stroll(0.7));
        self.add(7, LOOK, look(6.0));
        self.add(8, BOTH, around());
        self.add(9, 0, Kind::Rear(RandomStand::default()));
        true
    }

    fn monsters(&mut self, name: &str) -> bool {
        match name {
            "skeleton" | "stray" | "bogged" | "parched" | "wither_skeleton" => {
                // The goal of the held weapon joins them.
                self.add(2, 0, Kind::Sun(SunGoal::Avoid));
                self.add(3, MOVE, Kind::Sun(SunGoal::flee(1.0)));
                self.add(5, MOVE, stroll(1.0));
                self.add(6, LOOK, look(8.0));
                self.add(6, BOTH, around());
                self.add(1, TARGET, revenge());
                self.add(2, TARGET, players());
                self.add(3, TARGET, nearest(IRON_GOLEM, true));
                self.add(3, TARGET, nearest(Prey::BabyTurtle, true));
                if name == "wither_skeleton" {
                    let piglins = &["minecraft:piglin", "minecraft:piglin_brute"];
                    self.add(3, TARGET, nearest(Prey::Kinds(piglins), true));
                }
            }
            "spider" | "cave_spider" => {
                self.add(1, JUMP, Kind::Float);
                self.add(3, JUMP | MOVE, Kind::Leap { up: 0.4 });
                self.add(4, BOTH, melee(1.0, true));
                self.add(5, MOVE, stroll(0.8));
                self.add(6, LOOK, look(8.0));
                self.add(6, BOTH, around());
                let dark = |prey: Prey| hunt(Hunt::new(prey, 10, true).when(When::Dark));
                self.add(1, TARGET, revenge());
                self.add(2, TARGET, dark(Prey::Player));
                self.add(3, TARGET, dark(IRON_GOLEM));
            }
            "creeper" => {
                self.add(1, JUMP, Kind::Float);
                self.add(2, MOVE, Kind::Swell);
                self.add(4, BOTH, melee(1.0, false));
                self.add(5, MOVE, stroll(0.8));
                self.add(6, LOOK, look(8.0));
                self.add(6, BOTH, around());
                self.add(1, TARGET, players());
                self.add(2, TARGET, revenge());
            }
            "silverfish" => {
                self.add(1, JUMP, Kind::Float);
                self.add(1, JUMP, Kind::Snow);
                self.add(4, BOTH, melee(1.0, false));
                self.add(1, TARGET, revenge());
                self.add(2, TARGET, players());
            }
            "endermite" => {
                self.add(1, JUMP, Kind::Float);
                self.add(1, JUMP, Kind::Snow);
                self.add(2, BOTH, melee(1.0, false));
                self.add(3, MOVE, stroll(1.0));
                self.add(7, LOOK, look(8.0));
                self.add(8, BOTH, around());
                self.add(1, TARGET, revenge());
                self.add(2, TARGET, players());
            }
            "enderman" => {
                use super::super::stare::StareGoal;
                self.add(0, JUMP, Kind::Float);
                self.add(1, JUMP | MOVE, Kind::Stare(StareGoal::Freeze));
                self.add(2, BOTH, melee(1.0, false));
                self.add(7, MOVE, stroll(1.0));
                self.add(8, LOOK, look(8.0));
                self.add(8, BOTH, around());
                self.add(1, TARGET, Kind::Stare(StareGoal::find()));
                self.add(2, TARGET, revenge());
                let mite = Prey::Kinds(&["minecraft:endermite"]);
                self.add(3, TARGET, nearest(mite, true));
                self.add_anger(1, 4, false);
            }
            _ => return false,
        }
        true
    }

    // Illagers and the beasts they bring to raids.
    fn illagers(&mut self, name: &str) -> bool {
        let cast = |spell: u8| Kind::Spell(SpellGoal::spell(spell));
        match name {
            "pillager" => {
                self.add(0, JUMP, Kind::Float);
                self.add(3, BOTH, crossbow());
                self.add(8, MOVE, stroll_anywhere(0.6));
                self.add(9, LOOK, look_often(15.0, 1.0));
                self.add(10, LOOK, look_at_mobs(15.0));
                self.raider_targets(false, false);
            }
            "vindicator" => {
                self.add(0, JUMP, Kind::Float);
                self.add(5, BOTH, melee(1.0, false));
                self.add(8, MOVE, stroll_anywhere(0.6));
                self.add(9, LOOK, look_often(3.0, 1.0));
                self.add(10, LOOK, look_at_mobs(8.0));
                self.raider_targets(true, false);
                let johnny = Hunt::new(Prey::Anyone, 0, true).when(When::Johnny);
                self.add(4, TARGET, hunt(johnny));
            }
            "ravager" => {
                self.add(0, JUMP, Kind::Float);
                self.add(4, BOTH, melee(1.0, true));
                self.add(5, MOVE, stroll(0.4));
                self.add(6, LOOK, look(6.0));
                self.add(10, LOOK, look_at_mobs(8.0));
                self.add(2, TARGET, revenge());
                self.add(3, TARGET, players());
                self.add(4, TARGET, nearest(Prey::GrownVillager, true));
                self.add(4, TARGET, nearest(IRON_GOLEM, true));
            }
            "illusioner" | "evoker" => {
                self.add(0, JUMP, Kind::Float);
                self.add(1, BOTH, Kind::Spell(SpellGoal::Casting));
                if name == "evoker" {
                    self.add(4, 0, cast(SUMMON_VEX));
                    self.add(5, 0, cast(FANGS));
                    self.add(6, 0, cast(WOLOLO));
                } else {
                    self.add(4, 0, cast(MIRROR));
                    self.add(5, 0, cast(BLIND));
                    self.add(6, BOTH, bow(0.5, 20, 15.0));
                }
                self.add(8, MOVE, stroll_anywhere(0.6));
                self.add(9, LOOK, look_often(3.0, 1.0));
                self.add(10, LOOK, look_at_mobs(8.0));
                self.raider_targets(false, true);
            }
            _ => return false,
        }
        true
    }

    // Raiders strike back and go for players and villagers and golems.
    fn raider_targets(&mut self, sees_villagers: bool, caster: bool) {
        let remembers = if caster { 300 } else { 60 };
        self.add(1, TARGET, revenge());
        self.add(
            2,
            TARGET,
            hunt(Hunt::new(Prey::Player, 10, true).memory(remembers)),
        );
        let villagers = Hunt::new(Prey::Villager, 10, sees_villagers);
        self.add(3, TARGET, hunt(villagers.memory(remembers)));
        self.add(3, TARGET, nearest(IRON_GOLEM, !caster));
    }

    fn casters(&mut self, name: &str) -> bool {
        match name {
            "witch" => {
                self.add(1, JUMP, Kind::Float);
                let throw = SpellGoal::ranged(1.0, 60, 60, 10.0);
                self.add(2, BOTH, Kind::Spell(throw));
                self.add(2, MOVE, stroll(1.0));
                self.add(3, LOOK, look(8.0));
                self.add(3, BOTH, around());
                self.add(1, TARGET, revenge());
                self.add(2, TARGET, Kind::Spell(SpellGoal::heal_raiders()));
                self.add(3, TARGET, players());
            }
            "shulker" => {
                self.add(1, LOOK, look_often(8.0, 0.02));
                let shoot = SpellGoal::ShulkerAttack { attack_time: 0 };
                self.add(4, BOTH, Kind::Spell(shoot));
                self.add(7, 0, Kind::Spell(SpellGoal::ShulkerPeek { time: 0 }));
                self.add(8, BOTH, around());
                self.add(1, TARGET, revenge());
                self.add(2, TARGET, players());
                let foes = Hunt::new(Prey::Enemy(true), 10, true);
                self.add(3, TARGET, hunt(foes.when(When::Teamed)));
            }
            _ => return false,
        }
        true
    }

    fn swimmers(&mut self, name: &str) -> bool {
        match name {
            "cod" | "salmon" | "tropical_fish" | "pufferfish" => {
                self.add(0, MOVE, panic(1.25));
                self.add(4, MOVE, Kind::Herd(HerdGoal::swim(40)));
                if name == "pufferfish" {
                    self.add(1, 0, Kind::Puff);
                } else {
                    self.add(5, 0, Kind::Herd(HerdGoal::school()));
                }
            }
            "dolphin" => {
                let own = Kind::Dolphin;
                self.add(0, BOTH, own(DolphinGoal::Breathe));
                self.add(0, 0, own(DolphinGoal::FindWater));
                self.add(1, BOTH, own(DolphinGoal::Lead { stuck: false }));
                self.add(2, BOTH, own(DolphinGoal::Escort { player: None }));
                self.add(4, MOVE, Kind::Herd(HerdGoal::swim(10)));
                self.add(4, BOTH, around());
                self.add(5, LOOK, look(6.0));
                self.add(5, MOVE | JUMP, own(DolphinGoal::Leap { breached: false }));
                self.add(8, 0, own(DolphinGoal::follow(false)));
                self.add(8, 0, own(DolphinGoal::follow(true)));
                self.add(6, BOTH, melee(1.2000000476837158, true));
                self.add(1, TARGET, revenge());
            }
            "tadpole" => {
                self.add(0, MOVE, panic(2.0));
                self.add(0, MOVE, panic(1.25));
                self.add(4, MOVE, Kind::Herd(HerdGoal::swim(40)));
                self.add(5, MOVE, swim_on(0.5));
                self.add(6, LOOK, glance(&idle::PLAYERS));
            }
            "squid" | "glow_squid" => {
                self.add(0, 0, Kind::Squid(SquidGoal::Drift));
                self.add(1, 0, Kind::Squid(SquidGoal::Flee));
            }
            "guardian" | "elder_guardian" => {
                use super::super::guardian::GuardianGoal;
                let own = Kind::Guardian;
                let to = Vec3::ZERO;
                self.add(4, BOTH, own(GuardianGoal::Laser { time: 0 }));
                self.add(5, BOTH, own(GuardianGoal::GoHome { to }));
                self.add(7, BOTH, own(GuardianGoal::Roam { to }));
                self.add(8, LOOK, look(8.0));
                let kin = gaze(Gaze::Only("minecraft:guardian"), 12.0, 0.01);
                self.add(8, LOOK, kin);
                self.add(9, BOTH, around());
                self.add(1, TARGET, nearest(Prey::Swimmer, true));
            }
            "axolotl" => {
                self.add(1, BOTH, court(0.2, 2));
                self.add(2, TARGET, Kind::Swim(SwimGoal::Prey { next: 0 }));
                let fight = SwimGoal::Fight {
                    wait: 0,
                    lost: None,
                };
                self.add(3, BOTH, Kind::Swim(fight));
                self.add(5, MOVE, follow(0.6));
                let to = Vec3::ZERO;
                self.add(5, MOVE, Kind::Swim(SwimGoal::Shore { to, next: 0 }));
                self.add(6, MOVE, swim_on(0.5));
                self.add(7, LOOK, glance(&idle::PLAYERS));
            }
            "nautilus" | "zombie_nautilus" => {
                if name == "nautilus" {
                    self.add(0, MOVE, panic(1.6));
                    self.add(1, BOTH, court(0.4, 2));
                }
                self.add(2, TARGET, Kind::Swim(SwimGoal::Prey { next: 0 }));
                self.add(4, BOTH, Kind::Swim(SwimGoal::charge()));
                self.add(5, MOVE, swim_on(1.0));
            }
            _ => return false,
        }
        true
    }

    fn flyers(&mut self, name: &str) -> bool {
        let own = Kind::Sky;
        match name {
            "ghast" => {
                self.add(5, MOVE, own(SkyGoal::Float));
                self.add(7, LOOK, own(SkyGoal::Face));
                self.add(7, 0, own(SkyGoal::Shoot { charge: 0 }));
                self.add(1, TARGET, players());
            }
            "blaze" => {
                let burn = SkyGoal::Burn {
                    step: 0,
                    wait: 0,
                    unseen: 0,
                };
                self.add(4, BOTH, own(burn));
                let home = super::super::guardian::GuardianGoal::GoHome { to: Vec3::ZERO };
                self.add(5, MOVE, Kind::Guardian(home));
                self.add(7, MOVE, stroll(1.0));
                self.add(8, LOOK, look(8.0));
                self.add(8, BOTH, around());
                self.add(1, TARGET, revenge());
                self.add(2, TARGET, players());
            }
            "phantom" => {
                self.add(1, 0, own(SkyGoal::Plan { next: 0 }));
                let dive = SkyGoal::Dive {
                    look: 0,
                    scared: false,
                };
                self.add(2, MOVE, own(dive));
                let circle = SkyGoal::Circle {
                    angle: 0.0,
                    distance: 0.0,
                    height: 0.0,
                    clockwise: 0.0,
                };
                self.add(3, MOVE, own(circle));
                self.add(1, TARGET, Kind::Seek(TargetGoal::Dive { wait: 10 }));
            }
            "vex" => {
                self.add(0, JUMP, Kind::Float);
                self.add(4, MOVE, own(SkyGoal::Charge));
                self.add(8, MOVE, own(SkyGoal::Roam));
                self.add(9, LOOK, look_often(3.0, 1.0));
                self.add(10, LOOK, look_at_mobs(8.0));
                self.add(1, TARGET, revenge());
                self.add(2, TARGET, for_owner(Side::Summoner));
                self.add(3, TARGET, players());
            }
            "bee" => {
                self.add(0, BOTH, Kind::Sting(Default::default()));
                self.add(1, 0, Kind::Bee(BeeGoal::EnterHive));
                self.add(2, BOTH, breed(1.0));
                self.add(3, 0, Kind::Bee(BeeGoal::CheckHive(Default::default())));
                self.add(3, 0, Kind::Bee(BeeGoal::CheckFlower(Default::default())));
                let visit = BeeGoal::Pollinate(Default::default());
                self.add(4, MOVE, Kind::Bee(visit));
                self.add(5, 0, parent(1.25));
                self.add(5, 0, Kind::Bee(BeeGoal::FindHive));
                self.add(5, MOVE, Kind::Bee(BeeGoal::GoHome(Default::default())));
                self.add(6, MOVE, Kind::Bee(BeeGoal::GoToFlower { ticks: 0 }));
                self.add(7, 0, Kind::Bee(BeeGoal::GrowCrops));
                self.add(8, MOVE, Kind::Bee(BeeGoal::Wander));
                self.add(9, JUMP, Kind::Float);
                self.add(1, TARGET, revenge());
                self.add_anger(2, 3, true);
            }
            "allay" => {
                self.add(0, JUMP, Kind::Float);
                self.add(0, MOVE, panic(2.5));
                self.add(5, MOVE, Kind::Swim(SwimGoal::Hover { to: None, left: 0 }));
                self.add(6, LOOK, glance(&idle::CLOSE));
            }
            // Bats steer themselves.
            "bat" => {}
            _ => return false,
        }
        true
    }

    // Mobs with a brain and whatever else has no list.
    fn others(&mut self, species: Species, name: &str) {
        match species {
            Species::Boss if name == "wither" => {
                use super::super::boss::WitherGoal;
                let to = Vec3::ZERO;
                self.add(0, BOTH | JUMP, Kind::Wither(WitherGoal::Wait));
                let skulls = SpellGoal::ranged(1.0, 40, 40, 20.0);
                self.add(2, BOTH, Kind::Spell(skulls));
                self.add(5, MOVE, Kind::Wither(WitherGoal::Roam { to }));
                self.add(6, LOOK, look(8.0));
                self.add(7, BOTH, around());
                self.add(1, TARGET, revenge());
                self.add(2, TARGET, hunt(Hunt::new(Prey::WitherFoe, 0, false)));
            }
            Species::Boss => {}
            Species::Cube => self.cubes(name),
            _ if matches!(name, "piglin" | "piglin_brute" | "hoglin") => self.feuds(name),
            Species::Animal => {
                self.add(0, JUMP, Kind::Float);
                self.add(6, MOVE, stroll(1.0));
                self.add(7, LOOK, look(6.0));
                self.add(8, BOTH, around());
            }
            _ => {
                self.add(0, JUMP, Kind::Float);
                self.add(3, BOTH, melee(1.0, false));
                self.add(1, TARGET, revenge());
                if name == "zoglin" {
                    self.add(7, MOVE, wander(&idle::HOGLIN));
                    self.add(8, LOOK, glance(&idle::WATCHFUL));
                    self.add(2, TARGET, nearest(Prey::Rage, true));
                } else {
                    self.add(7, MOVE, stroll(1.0));
                    self.add(8, LOOK, look(8.0));
                    self.add(8, BOTH, around());
                    self.add(2, TARGET, players());
                }
            }
        }
    }

    // Piglins and hoglins fight and fear each other.
    fn feuds(&mut self, name: &str) {
        let to = Vec3::ZERO;
        let hoglin = name == "hoglin";
        let (pace, eyes): (_, &'static [Eyes]) = match name {
            "hoglin" => (&idle::HOGLIN, &idle::WATCHFUL),
            "piglin" => (&idle::PIGLINS, &idle::PIGLIN_EYES),
            _ => (&idle::BRUTES, &idle::BRUTE_EYES),
        };
        self.add(0, JUMP, Kind::Float);
        self.add(3, BOTH, melee(1.0, false));
        if hoglin {
            self.add(2, BOTH, court(0.6, 2));
            self.add(5, MOVE, Kind::Feud(FeudGoal::Shun { to }));
            self.add(6, MOVE, follow(0.6));
            self.add(6, MOVE, Kind::Feud(FeudGoal::Shy { to }));
        }
        if name == "piglin" {
            self.add(2, BOTH, crossbow());
            self.add(5, MOVE, Kind::Feud(FeudGoal::Party));
            self.add(6, MOVE, Kind::Feud(FeudGoal::Shun { to }));
            self.add(6, MOVE, Kind::Feud(FeudGoal::Pony));
            self.add(7, LOOK, Kind::Feud(FeudGoal::Envy));
        }
        if name != "piglin_brute" {
            self.add(4, MOVE, Kind::Feud(FeudGoal::Flee { to }));
        }
        self.add(7, MOVE, wander(pace));
        self.add(8, LOOK, glance(eyes));
        self.add(1, TARGET, Kind::Feud(FeudGoal::Fight { found: None }));
    }

    fn cubes(&mut self, name: &str) {
        use super::super::cube::CubeGoal;
        self.add(1, JUMP | MOVE, Kind::Cube(CubeGoal::Float));
        let turn = CubeGoal::Turn {
            next: 0,
            chosen: None,
        };
        self.add(4, LOOK, Kind::Cube(turn));
        self.add(5, JUMP | MOVE, Kind::Cube(CubeGoal::Hop));
        if name == "sulfur_cube" {
            self.add(2, LOOK, Kind::Cube(CubeGoal::Lure(Default::default())));
            self.add(3, LOOK, Kind::Cube(CubeGoal::Search(None)));
        } else {
            self.add(2, LOOK, Kind::Cube(CubeGoal::Attack { tired: 0 }));
            self.add(1, TARGET, players());
            self.add(3, TARGET, nearest(IRON_GOLEM, true));
        }
    }

    // The drinks take no flags.
    fn trader(&mut self) {
        use super::super::trader::{THREATS, TraderGoal};
        let t = Kind::Trader;
        self.add(0, JUMP, Kind::Float);
        self.add(0, 0, t(TraderGoal::Drink { milk: false }));
        self.add(0, 0, t(TraderGoal::Drink { milk: true }));
        self.add(1, MOVE | JUMP, t(TraderGoal::Trade));
        for threat in 0..THREATS.len() {
            self.add(1, MOVE, t(TraderGoal::Avoid { threat, path: None }));
        }
        self.add(1, MOVE, t(TraderGoal::Panic { to: Vec3::ZERO }));
        let (target, time) = (None, 0);
        self.add(1, LOOK, t(TraderGoal::LookAtTrader { target, time }));
        self.add(2, MOVE, t(TraderGoal::Wander));
        self.add(4, MOVE, t(TraderGoal::Restrict { to: Vec3::ZERO }));
        self.add(8, MOVE, t(TraderGoal::Stroll { to: Vec3::ZERO }));
        self.add(9, BOTH, t(TraderGoal::Interact { target, time }));
        self.add(10, LOOK, t(TraderGoal::LookAtMob { target, time }));
    }

    // The walks home and through the sea take no flags.
    fn turtle(&mut self) {
        use super::super::turtle::TurtleGoal;
        self.add(0, MOVE, panic(1.2));
        self.add(1, BOTH, breed(1.0));
        self.add(1, MOVE | JUMP, Kind::Turtle(TurtleGoal::lay_egg()));
        self.add(3, MOVE | JUMP, Kind::Turtle(TurtleGoal::go_to_water()));
        self.add(4, 0, Kind::Turtle(TurtleGoal::go_home()));
        self.add(7, 0, Kind::Turtle(TurtleGoal::travel()));
        self.add(8, LOOK, look(8.0));
        self.add(9, MOVE, stroll_every(1.0, 100, true));
    }

    /// Snow foxes go for fish first.
    pub(crate) fn sort_fox(&mut self, snowy: bool) {
        for g in &mut self.goals {
            let Kind::Seek(TargetGoal::Nearest(h)) = &g.kind else {
                continue;
            };
            g.priority = if h.wants_fish() == snowy { 4 } else { 6 };
        }
    }

    /// Lets a killer rabbit bite. False when it already does.
    pub(crate) fn set_fierce(&mut self) -> bool {
        if self.shoots.is_some() {
            return false;
        }
        self.shoots = Some(false);
        self.add(4, BOTH, melee(1.4, true));
        self.add(1, TARGET, revenge());
        self.add(2, TARGET, players());
        self.add(2, TARGET, nearest(Prey::Kinds(&["minecraft:wolf"]), true));
        true
    }

    fn ghast_goals(&mut self) {
        use super::super::happy_ghast::GhastGoal;
        self.add(3, JUMP, Kind::Ghast(GhastGoal::Float));
        self.add(4, BOTH, Kind::Ghast(GhastGoal::Lure(Default::default())));
        self.add(5, MOVE, Kind::Ghast(GhastGoal::Drift));
    }

    /// Starts over with the goals of a grown happy ghast or none for a young one.
    pub(crate) fn grow_ghast(&mut self, baby: bool) {
        for g in &mut self.goals {
            g.removed = true;
        }
        self.removals = true;
        if !baby {
            self.ghast_goals();
        }
    }

    /// Gives a skeleton horse the goal of a trap or takes it.
    pub(crate) fn set_trap(&mut self, trap: bool) {
        if std::mem::replace(&mut self.trap, trap) == trap {
            return;
        }
        if trap {
            self.add(1, 0, Kind::Trap);
            return;
        }
        for g in &mut self.goals {
            g.removed |= matches!(g.kind, Kind::Trap);
        }
        self.removals = true;
    }

    /// Gives a skeleton the goal of the weapon it holds.
    pub(crate) fn set_weapon(&mut self, shoots: bool) {
        if self.shoots == Some(shoots) {
            return;
        }
        self.shoots = Some(shoots);
        for g in &mut self.goals {
            if matches!(g.kind, Kind::Bow { .. } | Kind::Melee { .. }) {
                g.removed = true;
                self.removals = true;
            }
        }
        let goal = if shoots {
            bow(1.0, 20, 15.0)
        } else {
            melee(1.2, false)
        };
        self.add(4, BOTH, goal);
    }
}

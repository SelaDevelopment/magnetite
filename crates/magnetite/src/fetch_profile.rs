// Answers of the fetchprofile command.

use crate::game::Game;
use crate::profiles::Flight;
use magnetite_command::fetchprofile::{ProfileAsk, entity_report};
use magnetite_command::lang::render;
use magnetite_command::rules::id as rule;

use magnetite_entity::profile_to_nbt;
use magnetite_nbt::Tag;
use magnetite_protocol::packets::play::SystemChat;
use magnetite_protocol::types::{GameProfile, ProfileData, ResolvableProfile, SkinPatch};
use std::sync::Arc;

/// A profile somebody waits for.
pub(crate) struct Asked {
    ask: ProfileAsk,
    // The console without a player.
    to: Option<i32>,
    found: Arc<Flight<GameProfile>>,
}

fn saved(profile: GameProfile) -> Option<Tag> {
    profile_to_nbt(&ResolvableProfile {
        profile: ProfileData::Full(profile),
        skin: SkinPatch::default(),
    })
}

impl Game {
    /// Looks a profile up and answers later.
    pub(crate) fn ask_profile(&mut self, ask: ProfileAsk, to: Option<i32>) {
        let Some(p) = self.host.profiles.get() else {
            return;
        };
        let found = p.whole(&ask);
        self.admin.asked.push(Asked { ask, to, found });
    }

    /// Tells the profiles that were found or not.
    pub(crate) fn tell_profiles(&mut self) {
        if self.admin.asked.is_empty() {
            return;
        }
        let all = std::mem::take(&mut self.admin.asked);
        let (ready, waiting) = all.into_iter().partition(|a| a.found.finished().is_some());
        self.admin.asked = waiting;
        let ready: Vec<Asked> = ready;
        let feedback = self.world.cmd.rules.bool(rule::SEND_COMMAND_FEEDBACK);
        for a in ready {
            let profile = a.found.finished().flatten().and_then(saved);
            let message = match &profile {
                Some(_) if a.to.is_some() && !feedback => continue,
                Some(p) => a.ask.found(p),
                None => a.ask.missing(),
            };
            let Some(id) = a.to else {
                tracing::info!("{}", render(&message));
                continue;
            };
            if let Some(v) = self.views.get(&id) {
                v.link.send(&SystemChat {
                    message,
                    overlay: false,
                });
            }
        }
    }

    /// The profile of a player or a mannequin in its saved form.
    pub(crate) fn avatar_profile(&self, id: i32) -> Option<Tag> {
        if let Some(v) = self.views.get(&id) {
            return saved(v.link.profile.clone());
        }
        let e = self.ent(id)?;
        let mannequin = e.kind.name == "minecraft:mannequin";
        mannequin.then(|| profile_to_nbt(&e.mannequin_profile()))?
    }

    /// Shows a player the profile of the avatar they picked.
    pub(crate) fn show_profile(&mut self, player: i32, avatar: i32) {
        let Some(profile) = self.avatar_profile(avatar) else {
            return;
        };
        let Some(who) = self.command_target(avatar) else {
            return;
        };
        if !self.world.cmd.rules.bool(rule::SEND_COMMAND_FEEDBACK) {
            return;
        }
        let message = entity_report(self.shown_name_of(&who), &profile);
        if let Some(v) = self.views.get(&player) {
            v.link.send(&SystemChat {
                message,
                overlay: false,
            });
        }
    }
}

#[cfg(test)]
#[path = "fetch_profile_tests.rs"]
mod tests;

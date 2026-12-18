// Mobs in the front seat that lead the mob they ride.

use super::control::Op;
use super::path::Frame;
use crate::entity::Entity;
use magnetite_data::entities::EntityTypeInfo;

/// True when a mob type in the front seat leads a mount type.
pub fn leads(rider: &EntityTypeInfo, mount: &EntityTypeInfo) -> bool {
    let tagged = |tag| crate::ext::in_entity_tag(rider.id, tag);
    if tagged("minecraft:non_controlling_rider") {
        return false;
    }
    // Ravagers go their own way under a raider.
    mount.name != "minecraft:ravager" || !tagged("minecraft:raiders")
}

impl<P> Entity<P> {
    /// True while a mob leads the mob it rides instead of walking on its own.
    pub(super) fn leads_mount(&self) -> bool {
        self.led_frame().is_some()
    }

    /// The body of the mob it leads.
    pub(crate) fn led_frame(&self) -> Option<&Frame> {
        self.vehicle?;
        self.mob()?.x.leads.as_deref()
    }

    /// True when the mob thinks for itself.
    pub fn can_be_led(&self) -> bool {
        self.mob().is_some_and(|m| !m.x.no_ai) && self.is_alive()
    }

    /// Gives the reins to the mob in the front seat or takes them back.
    pub fn set_led(&mut self, led: bool) {
        if let Some(m) = self.mob_mut()
            && m.x.led != led
        {
            m.x.led = led;
            m.nav.stop();
        }
    }

    /// A rider hands the way it planned to its mount and learns how far that got.
    pub fn steer<Q>(&mut self, mount: &mut Entity<Q>) {
        let frame = Frame::own(mount);
        let (Some(r), Some(m)) = (self.mob_mut(), mount.mob_mut()) else {
            return;
        };
        match &mut r.x.leads {
            Some(old) => **old = frame,
            none => *none = Some(Box::new(frame)),
        }
        r.nav.share(&mut m.nav);
        if r.move_ctl.op == Op::MoveTo {
            m.move_ctl
                .set_wanted(r.move_ctl.wanted, r.move_ctl.speed_mod);
        }
        r.move_ctl.op = Op::Wait;
    }
}

#[cfg(test)]
#[path = "steer_tests.rs"]
mod tests;

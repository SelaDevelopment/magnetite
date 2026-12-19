use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::failed;

type R = Result<i32, CommandError>;

pub fn ride(c: &mut Ctx) -> R {
    let passenger = c.targets("target", false, true)?.remove(0);
    if c.has("dismount") {
        let vehicle = c
            .server
            .relation(passenger.id, "vehicle")
            .first()
            .copied()
            .and_then(|v| c.server.entities().into_iter().find(|e| e.id == v));
        if !c.server.dismount(passenger.id) {
            return Err(failed("commands.ride.not_riding", c.named(&passenger)));
        }
        c.ok(
            tr(
                "commands.ride.dismount.success",
                vec![
                    c.named(&passenger),
                    vehicle.map_or_else(|| text(""), |v| c.named(&v)),
                ],
            ),
            true,
        );
        return Ok(1);
    }
    let vehicle = c.targets("vehicle", false, true)?.remove(0);
    match c.server.mount(passenger.id, vehicle.id) {
        Ok(()) => {
            c.ok(
                tr(
                    "commands.ride.mount.success",
                    vec![c.named(&passenger), c.named(&vehicle)],
                ),
                true,
            );
            Ok(1)
        }
        Err(key) => {
            let args = if key.ends_with("already_riding") {
                vec![c.named(&passenger)]
            } else if key.ends_with("cant_ride_players") {
                vec![]
            } else {
                vec![c.named(&passenger), c.named(&vehicle)]
            };
            Err(tr(key, args).into())
        }
    }
}

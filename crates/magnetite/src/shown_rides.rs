// Riding changes that wait until a running event ends.

use crate::host::GameHost;
use crate::host_ops::Pending;

/// One queued riding change.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Ride {
    Mount {
        rider: i32,
        vehicle: i32,
    },
    Leave {
        rider: i32,
    },
    /// Only when the rider sits on that vehicle.
    Drop {
        rider: i32,
        vehicle: i32,
    },
    Empty {
        vehicle: i32,
    },
}

impl Ride {
    // The vehicle of a rider after the change.
    fn vehicle(self, id: i32, now: i32) -> i32 {
        match self {
            Self::Mount { rider, vehicle } if rider == id => vehicle,
            Self::Leave { rider } if rider == id => -1,
            Self::Drop { rider, vehicle } if rider == id && vehicle == now => -1,
            Self::Empty { vehicle } if vehicle == now => -1,
            _ => now,
        }
    }

    // Changes the riders of a vehicle.
    fn riders(self, id: i32, list: &mut Vec<i32>) {
        match self {
            Self::Mount { rider, vehicle } => {
                list.retain(|r| *r != rider);
                if vehicle == id {
                    list.push(rider);
                }
            }
            Self::Leave { rider } => list.retain(|r| *r != rider),
            Self::Drop { rider, vehicle } if vehicle == id => list.retain(|r| *r != rider),
            Self::Empty { vehicle } if vehicle == id => list.clear(),
            Self::Drop { .. } | Self::Empty { .. } => {}
        }
    }
}

impl GameHost {
    fn queued_rides(&self) -> Vec<Ride> {
        let mut out: Vec<Ride> = self
            .ops
            .lock()
            .pending
            .iter()
            .filter_map(|p| match p {
                Pending::MobState(id, key, v) => crate::host_species::ride_of(*id, key, v),
                _ => None,
            })
            .collect();
        out.extend(self.player_ops.lock().rides());
        out
    }

    /// The vehicle an entity sits on once the queued changes land.
    pub(crate) fn vehicle_shown(&self, id: i32, now: i32) -> i32 {
        self.queued_rides()
            .into_iter()
            .fold(now, |at, r| r.vehicle(id, at))
    }

    /// The riders of an entity once the queued changes land.
    pub(crate) fn riders_shown(&self, id: i32, mut now: Vec<i32>) -> Vec<i32> {
        for r in self.queued_rides() {
            r.riders(id, &mut now);
        }
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn later_changes_win() {
        let all = [
            Ride::Mount {
                rider: 1,
                vehicle: 9,
            },
            Ride::Mount {
                rider: 2,
                vehicle: 9,
            },
            Ride::Drop {
                rider: 2,
                vehicle: 8,
            },
            Ride::Leave { rider: 1 },
        ];
        let vehicle = |id| all.iter().fold(-1, |at, r| r.vehicle(id, at));
        assert_eq!((vehicle(1), vehicle(2)), (-1, 9));
        let mut on = vec![5];
        for r in all {
            r.riders(9, &mut on);
        }
        assert_eq!(on, [5, 2]);
        Ride::Empty { vehicle: 9 }.riders(9, &mut on);
        assert!(on.is_empty());
        assert_eq!(Ride::Empty { vehicle: 9 }.vehicle(2, 9), -1);
    }
}

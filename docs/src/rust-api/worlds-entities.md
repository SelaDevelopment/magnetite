# Worlds, entities and players in Rust plugins

Handles and locations let a Rust plugin read and change worlds, entities and players.

## Handles

| Handle | Wraps | Equality |
|---|---|---|
| WorldHandle | World trait object | WorldId |
| EntityHandle | Entity trait object | EntityId |
| PlayerHandle | Player trait object | EntityId |

- Handles are cheap clones. Store them, move them across threads, use them as map keys.
- Entity ids are not reused. After an entity is gone, is_valid turns false and calls return Error::EntityGone, or Error::PlayerOffline for a player who left.
- PlayerHandle::entity gives the same player as an EntityHandle.

## Reads and writes

Every method is safe from any thread. The result depends on where you call it:

| Call site | Reads | Writes return |
|---|---|---|
| Block write in a tile or entity task, inside its lease | Live | WriteOutcome::Immediate |
| Anything else | Live where the thread may read it, published state otherwise, plus your pending writes | WriteOutcome::Deferred, applied at the end of P5 or in P6 |

```rust
use magnetite_api::prelude::*;

fn bounce(player: &PlayerHandle) -> Result<()> {
    let mut to = player.location()?;
    to.position.y += 10.0;
    let outcome = player.teleport(to)?;
    let now = player.location()?;
    assert_eq!(now.position, to.position);
    if outcome == WriteOutcome::Deferred {
        player.send_message(Component::text("Teleport applies at the end of this tick"))?;
    }
    Ok(())
}
```

The read after teleport sees the destination either way. That is the read-your-writes overlay.

## Immediate or nothing

set_block_in_lease never defers. It works in tile and entity tasks. Outside their lease it fails with Error::OutOfLease, and everywhere else with Error::WrongContext. Use it when you must observe the physical result, such as neighbour updates, in the same tick.

```rust
use magnetite_api::prelude::*;

fn place_now(world: &WorldHandle, pos: BlockPos, state: BlockState) -> Result<bool> {
    match world.set_block_in_lease(pos, state) {
        Ok(()) => Ok(true),
        Err(Error::OutOfLease(_)) => Ok(false),
        Err(other) => Err(other),
    }
}
```

## Worlds

- The overworld, the_nether and the_end are all first class. Entities, blocks, events and tile tasks work in each.
- Block reads work in a tile of the same world, in the main window for any loaded world, and elsewhere on the Server thread for the world being ticked. Other cases fail with Error::WrongContext.
- Pending block writes show up in reads straight away in every world.
- Mobs and players can be teleported within a world or across worlds, pushed with a velocity, and renamed.

## Spawning

- World::spawn_entity returns an **embryo**. Its id is real at once.
- Setters on an embryo apply before the entity first appears. is_embryo turns false once it is in the world.

## Snapshots

Snapshots are plain data. A region snapshot includes your pending writes and shows unloaded chunks as air. It needs a thread that may read blocks and holds at most 4,194,304 blocks.

| Method | Returns |
|---|---|
| Entity::snapshot | EntitySnapshot |
| Player::player_snapshot | PlayerSnapshot |
| World::snapshot_region | RegionSnapshot of a box of blocks |

```rust
use magnetite_api::prelude::*;

fn count_air(world: &WorldHandle, a: BlockPos, b: BlockPos) -> Result<usize> {
    let region = world.snapshot_region(a, b)?;
    Ok(region.count(BlockState::AIR))
}
```

## Bulk edits

BlockBatch writes many blocks in one call.

```rust
use magnetite_api::batch::BatchFlags;
use magnetite_api::prelude::*;

fn clear_box(world: &WorldHandle, a: BlockPos, b: BlockPos) -> Result<()> {
    let mut batch = BlockBatch::new(world.id());
    batch.fill(a, b, BlockState::AIR);
    let batch = batch
        .with_flags(BatchFlags::NO_NEIGHBOR_UPDATES | BatchFlags::DEFER_LIGHTING)
        .on_complete(|report| eprintln!("cleared {} blocks", report.blocks_changed));
    world.apply_batch(batch)?;
    Ok(())
}
```

| Flag | Effect |
|---|---|
| NO_NEIGHBOR_UPDATES | Skip neighbour and shape updates |
| DEFER_LIGHTING | Relight touched chunks later in the background |
| NO_DROPS | Replaced containers keep their contents |

- The flags are not applied yet.
- A batch inside the lease of a tile or entity task applies at once. Otherwise it is queued like any other write.
- on_complete runs inside apply_batch on the calling thread, also when the batch is only queued. blocks_changed counts every block of the batch.

## Tiles

server.tiles returns TileInfo:

| Method | Gives |
|---|---|
| geometry | Tile size and halo |
| tile_of | Tile owning a block |
| tile_of_entity | Tile an entity is homed in |
| stats, active_tiles | Per-tile MSPT, chunk, entity and player counts. The quarantine state is always Normal for now |
| current_tile | Lease held by the calling thread |
| in_current_lease | Whether a write would apply immediately |

TileGeometry also works without a server: tile_of_chunk, owned, lease and lease_contains are pure functions.

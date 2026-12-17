# Events in Rust plugins

Listeners let a Rust plugin react to what happens in the game, change it or stop it.

## Two kinds of listener

| Method | Body | Runs on | Use for |
|---|---|---|---|
| listen | Fn, Send and Sync | The thread that fires the event, in parallel across tiles | Most listeners |
| listen_serial | FnMut and Send | The Server thread, through lease lending | State that is not thread safe |

Both see the same lease. A serial listener for a tile event borrows that tile's lease.

```rust
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use magnetite_api::prelude::*;

fn register(ctx: &PluginContext) -> Result<()> {
    let moves = Arc::new(AtomicU64::new(0));
    let counter = moves.clone();
    ctx.events().listen::<PlayerMoveEvent>(EventPriority::Monitor, move |_event, _cx| {
        counter.fetch_add(1, Ordering::Relaxed);
    })?;

    let mut seen = std::collections::HashSet::new();
    ctx.events().listen_serial::<PlayerJoinEvent>(EventPriority::Normal, move |event, _cx| {
        if seen.insert(event.player().uuid()) {
            event.join_message = Some(Component::text("First visit this session"));
        }
    })?;
    Ok(())
}
```

## Priorities

| Priority | Order | May change the event |
|---|---|---|
| Lowest | First | Yes |
| Low | | Yes |
| Normal | Default | Yes |
| High | | Yes |
| Highest | | Yes |
| Monitor | Last | No, observe only |

- Same priorities as Bukkit and the Java API.
- At equal priority, Rust listeners run before Java listeners.

## Cancelling

```rust
use magnetite_api::prelude::*;

fn protect_spawn(ctx: &PluginContext) -> Result<()> {
    let options = ListenerOptions::new(EventPriority::High).ignore_cancelled(true);
    ctx.events().listen::<BlockBreakEvent>(options, |event, _cx| {
        let pos = event.pos();
        if pos.x.abs() < 16 && pos.z.abs() < 16 {
            event.cancel();
        }
    })?;
    Ok(())
}
```

- Cancellable events implement Cancellable: set_cancelled and cancel.
- With ignore_cancelled, the listener is skipped once an earlier listener cancelled.

## Built-in events

| Event | Phase | Thread | Cancellable |
|---|---|---|---|
| PlayerJoinEvent | P2 | Tile that owns the spawn position | No |
| PlayerQuitEvent | P2 | Player's tile | No |
| PlayerMoveEvent | P2, batched per tile | Player's tile | Yes |
| PlayerChatEvent | None | Async pool | Yes |
| BlockBreakEvent | P2 | Player's tile | Yes |
| BlockPlaceEvent | P2 | Player's tile | Yes |
| EntityDamageEvent | P2 for player attacks, P4 otherwise | Attacker's or victim's tile | Yes |
| ServerTickEvent | P6, start and end | Server thread | No |

Each event's EventInfo lists its phase and the Java classes it is bridged to.

## Custom events

```rust
use magnetite_api::event::EventInfo;
use magnetite_api::prelude::*;

struct BountyClaimed {
    pub hunter: PlayerHandle,
    pub reward: u32,
}

impl Event for BountyClaimed {
    const INFO: EventInfo = EventInfo::custom("BountyClaimed", false);
}

fn claim(ctx: &PluginContext, hunter: PlayerHandle) -> Result<()> {
    if ctx.events().has_listeners::<BountyClaimed>() {
        let mut event = BountyClaimed { hunter, reward: 100 };
        ctx.events().call(&mut event)?;
    }
    Ok(())
}
```

- Custom events fire where call is made. Serial listeners still go through the Server thread.
- has_listeners reads the event flags. Skip building costly events nobody listens to.

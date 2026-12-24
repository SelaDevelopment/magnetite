# Events in Rust plugins

Listeners let a Rust plugin react to what happens in the game, change it or stop it.

## Two kinds of listener

| Method | Body | Runs on | Use for |
|---|---|---|---|
| listen | Fn, Send and Sync | The thread that fires the event, in parallel across tiles | Most listeners |
| listen_serial | FnMut and Send | The thread that fires the event, one call at a time | State that is not thread safe |

Both see the lease of the tile that fires the event.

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
            let _ = event.player().send_message(Component::text("First visit this session"));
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
| Monitor | Last | No, by convention |

- Same priorities as Bukkit and the Java API.
- Rust listeners run before all Java listeners.
- Monitor listeners of joins, quits, moves, chat and commands run after the Java listeners and see the final result.
- For damage and broken blocks the Java listeners run first.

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
| PlayerJoinEvent | P0 | Server thread | No |
| PlayerQuitEvent | P0 | Server thread | No |
| PlayerMoveEvent | P2 | Player's tile | Yes |
| PlayerChatEvent | P1 | Server thread | Yes |
| PlayerCommandEvent | P6 | Server thread | Yes |
| BlockBreakEvent, BlockPlaceEvent | P2 | Player's tile | Yes |
| PlayerInteractEvent, PlayerInteractEntityEvent, InventoryClickEvent | P2 | Player's tile | Yes |
| EntityDamageEvent | P2 for player attacks, P4 otherwise | Attacker's or victim's tile, or the Server thread for damage done there | Yes |
| EntityDeathEvent | With the damage that killed | As for damage | No |
| ExplosionEvent | P5 or P6, when the explosion is applied | Server thread | Yes |
| ServerTickEvent | P6, start and end | Server thread | No |

## What listeners can change

| Event | Field | Effect |
|---|---|---|
| PlayerJoinEvent | join_message | The line everyone gets. None or an empty text shows none |
| PlayerQuitEvent | quit_message | Same as join_message |
| PlayerMoveEvent | to | The player is teleported there instead, also into another world. The Java listeners then hear a teleport and no move |
| PlayerChatEvent | message | The text of the line |
| PlayerCommandEvent | command | The line that runs |
| BlockBreakEvent | drop_items, experience | What the block gives outside creative mode. The experience is given for every tool |
| EntityDamageEvent | amount | The damage before armor |
| ExplosionEvent | blocks | The blocks that break |

Java listeners get the message, text or line the Rust listeners left, and what they leave is used.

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

- Custom events fire where call is made. Serial listeners run there too, one call at a time.
- A serial listener that fires its own event is not called again for it. The server logs an error.
- Listeners get events with the same name, Rust type path and size. Two plugins share an event through a common crate.
- has_listeners reads the event flags. Skip building costly events nobody listens to.

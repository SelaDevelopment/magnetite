# Metrics in the Java API

> **Not available yet.** magnetite-api holds only the interfaces. The server does not provide them, so on Magnetite too Magnetite.find() is empty and Magnetite.server() throws IllegalStateException. This page describes the plan. Java plugins use the Paper API today.

MetricsService exposes how each tick spends its time: overall, per phase, per tile, on the Server thread and per plugin. All calls are cheap and thread-safe, and values are as of the last completed tick.

## Windows

| MetricsWindow | Ticks |
|---|---|
| SECONDS_5 | 100 |
| SECONDS_10 | 200 |
| MINUTE_1 | 1,200 |
| MINUTES_5 | 6,000 |
| MINUTES_15 | 18,000 |

Windows count ticks, so a lagging server covers more wall time.

## What is measured

| Call | Returns | Use it for |
|---|---|---|
| tps(window) | TPS, at most 20 | headline health |
| tickTimes(window) | TickHistogram | MSPT mean, min, max, percentiles, buckets |
| phase(phase, window), phases(window) | PhaseTiming for P0 to P7 | which phase is slow |
| tiles(window, limit) | TileTiming list | hot spots in the world |
| serverThread(window) | ServerThreadLoad | legacy plugin pressure |
| plugin(plugin, window), plugins(window) | PluginTiming | which plugin costs what |

## Tick time

```java
MetricsService metrics = Magnetite.server().metrics();
TickHistogram ticks = metrics.tickTimes(MetricsWindow.MINUTE_1);

sender.sendMessage(String.format("TPS %.2f  mean %.1f ms  p99 %.1f ms  max %.1f ms",
        metrics.tps(MetricsWindow.MINUTE_1),
        ticks.meanMillis(), ticks.percentileMillis(99), ticks.maxMillis()));
```

## Phases

- meanMillis is wall time. workerMillis is CPU time summed over all threads.
- parallelism() is their ratio. A low value for P2 to P4 means a few tiles dominate.

```java
metrics.phases(MetricsWindow.SECONDS_10).forEach((phase, t) ->
        sender.sendMessage(String.format("%s %-11s %6.2f ms  x%.1f",
                phase.label(), phase, t.meanMillis(), t.parallelism())));
```

## Tiles

```java
for (TileTiming t : metrics.tiles(MetricsWindow.MINUTE_1, 10)) {
    sender.sendMessage(String.format("%d,%d  mean %.2f ms  max %.2f ms  quarantined %d ticks",
            t.pos().x(), t.pos().z(), t.meanMillis(), t.maxMillis(), t.quarantinedTicks()));
}
```

Tile.msptAverage gives the same mean over the last 100 ticks without a window.

## Server thread

The Server thread runs every legacy listener and sync task. Its budget is about 35 ms per tick.

| ServerThreadLoad field | Meaning |
|---|---|
| busyMillis | total busy time per tick |
| eventMillis | event dispatch on lent leases |
| taskMillis | P6 sync tasks |
| handoffsPerTick | worker to Server thread handoffs |
| meanHandoffMicros | how long a worker waited per handoff |

```java
ServerThreadLoad load = metrics.serverThread(MetricsWindow.SECONDS_10);
if (load.busyMillis() > 35) {
    plugin.getLogger().warning(String.format("Server thread at %.1f ms per tick", load.busyMillis()));
}
```

## Plugins

| PluginTiming field | Meaning |
|---|---|
| serverThreadMillis | Server thread time per tick, all sources |
| eventMillis | in event handlers |
| taskMillis | in scheduler tasks |
| workerMillis | parallel code on workers and in P1 |
| eventCalls, taskRuns | counts over the window |

```java
for (PluginTiming p : metrics.plugins(MetricsWindow.MINUTE_1)) {
    sender.sendMessage(String.format("%-20s %.2f ms  events %.2f  tasks %.2f  parallel %.2f",
            p.plugin(), p.serverThreadMillis(), p.eventMillis(), p.taskMillis(), p.workerMillis()));
}
```

A plugin high on this list is a good candidate for @ParallelSafe on its hottest listeners. See [Threading](threading.md).

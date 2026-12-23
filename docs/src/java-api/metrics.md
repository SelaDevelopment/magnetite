# Metrics in the Java API

MetricsService exposes how each tick spends its time: overall, per phase, per tile, on the Server thread and per plugin. All calls are cheap and thread-safe, and values are as of the last completed tick.

The server always keeps the tick rate, the tick times, the phases and the Server thread load. It times tiles and plugins only while a plugin wants to know them:

- The first call of tiles starts to time the tiles.
- The first call of plugin, plugins or serverThread starts to time the plugins.
- So the first answer has no tile and no plugin times. Ask again a few seconds later.
- The server stops after 18,000 ticks without such a call.

## Windows

| MetricsWindow | Ticks |
|---|---|
| SECONDS_5 | 100 |
| SECONDS_10 | 200 |
| MINUTE_1 | 1,200 |
| MINUTES_5 | 6,000 |
| MINUTES_15 | 18,000 |

Windows count ticks, so a lagging server covers more wall time. Until the server ran that long, a window covers the ticks so far.

tps and tickTimes cover exactly the last ticks. The other values move on in steps of a tenth of the window, so they cover between nine and ten tenths of it.

## What is measured

| Call | Returns | Use it for |
|---|---|---|
| tps(window) | TPS, at most 20 | headline health |
| tickTimes(window) | TickHistogram | MSPT mean, min, max, percentiles and buckets that double in size |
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

- meanMillis is wall time per tick and maxMillis the longest one. workerMillis is the work of the Server thread and all tile workers added up.
- parallelism() is their ratio, so about how many threads worked at once. A low value for P2 to P4 means a few tiles dominate.
- Every world counts. The players, blocks and entities of the other worlds are part of P2, P3 and P4 too.

```java
metrics.phases(MetricsWindow.SECONDS_10).forEach((phase, t) ->
        sender.sendMessage(String.format("%s %-11s %6.2f ms  x%.1f",
                phase.label(), phase, t.meanMillis(), t.parallelism())));
```

## Tiles

The list holds the tiles of all worlds. The one that took most time in the window comes first. A tile covers 4 by 4 chunks.

| TileTiming field | Meaning |
|---|---|
| worldId, pos | world and tile |
| meanMillis, maxMillis | mean and longest time of the ticks in which the tile ran |
| activeTicks | ticks in which the tile ran |

```java
for (TileTiming t : metrics.tiles(MetricsWindow.MINUTE_1, 10)) {
    sender.sendMessage(String.format("%d,%d  mean %.2f ms  max %.2f ms  active %d ticks",
            t.pos().x(), t.pos().z(), t.meanMillis(), t.maxMillis(), t.activeTicks()));
}
```

## Server thread

The Server thread runs every legacy listener and sync task. Its budget is about 35 ms per tick.

| ServerThreadLoad field | Meaning |
|---|---|
| busyMillis | all work per tick, without the time it waited for workers |
| eventMillis | event listeners of plugins |
| taskMillis | sync scheduler tasks of plugins |
| handoffsPerTick | how often a worker gave work to the Server thread |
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
| serverThreadMillis | Server thread time in listeners, tasks, commands and packet listeners |
| eventMillis | the part in event listeners |
| taskMillis | the part in scheduler tasks |
| workerMillis | the same code on every other thread, such as async tasks |
| eventCalls, taskRuns | counts over the window |

Times are per tick. When a listener calls an event itself, the time of the listeners of that event counts for their own plugins. plugins returns the most expensive plugin first.

```java
for (PluginTiming p : metrics.plugins(MetricsWindow.MINUTE_1)) {
    sender.sendMessage(String.format("%-20s %.2f ms  events %.2f  tasks %.2f  parallel %.2f",
            p.plugin(), p.serverThreadMillis(), p.eventMillis(), p.taskMillis(), p.workerMillis()));
}
```

Time in callbacks the server runs for other reasons, such as inventory or chunk load callbacks, is not counted for a plugin.

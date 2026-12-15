package dev.magnetite.bridge.server;

import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.command.SourceStack;
import dev.magnetite.bridge.generator.StructureWatch;
import dev.magnetite.bridge.world.MagnetiteWorld;
import io.papermc.paper.event.world.StructuresLocateEvent;
import io.papermc.paper.event.world.WorldDifficultyChangeEvent;
import io.papermc.paper.event.world.WorldGameRuleChangeEvent;
import io.papermc.paper.event.world.border.WorldBorderBoundsChangeEvent;
import io.papermc.paper.event.world.border.WorldBorderBoundsChangeFinishEvent;
import io.papermc.paper.event.world.border.WorldBorderCenterChangeEvent;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import java.util.ArrayList;
import java.util.List;
import java.util.Set;
import org.bukkit.Difficulty;
import org.bukkit.GameRule;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.command.CommandSender;
import org.bukkit.event.world.AsyncStructureGenerateEvent;
import org.bukkit.event.world.AsyncStructureSpawnEvent;
import org.bukkit.generator.structure.Structure;

/** Hook events of world settings, borders and structures. */
final class WorldHooks {

    static final int LOCATE = 329;
    static final int DIFFICULTY = 330;
    static final int GAME_RULE = 331;
    static final int BORDER_BOUNDS = 332;
    static final int BORDER_FINISH = 333;
    static final int BORDER_CENTER = 334;
    static final int STRUCTURE_START = 335;
    static final int STRUCTURE_PLACE = 336;
    static final int STRUCTURE_TRANSFORM = 337;

    // Events that run on world generation threads.
    static final Set<Integer> NETWORK = Set.of(STRUCTURE_START, STRUCTURE_PLACE, STRUCTURE_TRANSFORM);

    private static final int FOUND = 2;
    private static final int CHANGED = 4;

    private WorldHooks() {
    }

    static void add() {
        Hooks.on(LOCATE, "LOCATE", WorldHooks::locate, StructuresLocateEvent::getHandlerList);
        Hooks.on(DIFFICULTY, "DIFFICULTY", WorldHooks::difficulty, WorldDifficultyChangeEvent::getHandlerList);
        Hooks.on(GAME_RULE, "GAME_RULE", WorldHooks::gameRule, WorldGameRuleChangeEvent::getHandlerList);
        Hooks.on(BORDER_BOUNDS, "BORDER_BOUNDS", WorldHooks::borderBounds,
                WorldBorderBoundsChangeEvent::getHandlerList);
        Hooks.on(BORDER_FINISH, "BORDER_FINISH", in -> {
            Hooks.call(in, new WorldBorderBoundsChangeFinishEvent(in.world, in.world.getWorldBorder(), in.f64(),
                    in.f64(), in.f64()));
            return Hooks.NONE;
        }, WorldBorderBoundsChangeFinishEvent::getHandlerList);
        Hooks.on(BORDER_CENTER, "BORDER_CENTER", WorldHooks::borderCenter,
                WorldBorderCenterChangeEvent::getHandlerList);
        Hooks.on(STRUCTURE_START, "STRUCTURE_START",
                in -> EventIn.result(in.world != null && !StructureWatch.spawns(in.server.plugins(), in.world, in.in)).toBytes(),
                AsyncStructureSpawnEvent::getHandlerList);
        Hooks.on(STRUCTURE_PLACE, "STRUCTURE_PLACE",
                in -> new Wire.Writer().i32(in.world == null ? 0
                        : StructureWatch.generates(in.server.plugins(), in.world, in.in)).toBytes(),
                AsyncStructureGenerateEvent::getHandlerList);
        Hooks.on(STRUCTURE_TRANSFORM, "STRUCTURE_TRANSFORM", in -> StructureWatch.transform(in.world, in.in),
                AsyncStructureGenerateEvent::getHandlerList);
    }

    // Origin, radius, flag and structures. Result a place or the new search.
    private static byte[] locate(EventIn in) {
        Location origin = new Location(in.world, in.i32(), in.i32(), in.i32());
        int radius = in.i32();
        boolean unexplored = in.flag();
        int n = in.i32();
        List<Structure> structures = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            NamespacedKey key = NamespacedKey.fromString(in.text());
            Structure structure = key == null ? null : structures().get(key);
            if (structure != null) {
                structures.add(structure);
            }
        }
        StructuresLocateEvent event = Hooks.call(in,
                new StructuresLocateEvent(in.world, origin.clone(), structures, radius, unexplored));
        if (event.isCancelled()) {
            return EventIn.result(true).toBytes();
        }
        StructuresLocateEvent.Result found = event.getResult();
        if (found != null) {
            return EventIn.result(false, FOUND).i32(found.pos().blockX()).i32(found.pos().blockY())
                    .i32(found.pos().blockZ()).text(name(found.structure())).toBytes();
        }
        Location from = event.getOrigin();
        Wire.Writer w = EventIn.result(false, CHANGED).i32(from.getBlockX()).i32(from.getBlockY())
                .i32(from.getBlockZ()).i32(event.getRadius()).i32(event.shouldFindUnexplored() ? 1 : 0)
                .i32(event.getStructures().size());
        for (Structure structure : event.getStructures()) {
            w.text(name(structure));
        }
        return w.toBytes();
    }

    private static Registry<Structure> structures() {
        return RegistryAccess.registryAccess().getRegistry(RegistryKey.STRUCTURE);
    }

    private static String name(Structure structure) {
        NamespacedKey key = structures().getKey(structure);
        return key == null ? "" : key.toString();
    }

    private static byte[] difficulty(EventIn in) {
        CommandSender by = ServerHooks.sender(in, in.i32());
        Difficulty difficulty = Difficulty.getByValue(in.i32());
        if (difficulty != null) {
            Hooks.call(in, new WorldDifficultyChangeEvent(in.world, by == null ? null : SourceStack.of(by),
                    difficulty));
        }
        return Hooks.NONE;
    }

    // Sender, rule and value. Result the value to store.
    private static byte[] gameRule(EventIn in) {
        CommandSender by = ServerHooks.sender(in, in.i32());
        NamespacedKey key = NamespacedKey.fromString(in.text());
        String value = in.text();
        GameRule<?> rule = key == null ? null : Registry.GAME_RULE.get(key);
        if (rule == null) {
            return EventIn.result(false).text(value).toBytes();
        }
        WorldGameRuleChangeEvent event = Hooks.call(in, new WorldGameRuleChangeEvent(in.world, by, rule, value));
        return EventIn.result(event.isCancelled()).text(event.getValue()).toBytes();
    }

    private static byte[] borderBounds(EventIn in) {
        MagnetiteWorld world = in.world;
        WorldBorderBoundsChangeEvent.Type type = in.flag() ? WorldBorderBoundsChangeEvent.Type.STARTED_MOVE
                : WorldBorderBoundsChangeEvent.Type.INSTANT_MOVE;
        WorldBorderBoundsChangeEvent event = Hooks.call(in, new WorldBorderBoundsChangeEvent(world,
                world.getWorldBorder(), type, in.f64(), in.f64(), in.i64()));
        return EventIn.dbl(EventIn.result(event.isCancelled()), event.getNewSize()).i64(event.getDurationTicks())
                .toBytes();
    }

    private static byte[] borderCenter(EventIn in) {
        Location from = new Location(in.world, in.f64(), 0, in.f64());
        Location to = new Location(in.world, in.f64(), 0, in.f64());
        WorldBorderCenterChangeEvent event = Hooks.call(in,
                new WorldBorderCenterChangeEvent(in.world, in.world.getWorldBorder(), from, to));
        Location chosen = event.getNewCenter();
        return EventIn.dbl(EventIn.dbl(EventIn.result(event.isCancelled()), chosen.getX()), chosen.getZ()).toBytes();
    }
}

package dev.magnetite.bridge.vanilla;

import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import net.minecraft.server.MinecraftServer;

/** What the Minecraft objects of plugins do each tick. */
public final class LiveTick {

    private static final Set<LiveChunks> OPEN = ConcurrentHashMap.newKeySet();

    private static volatile long now;

    private LiveTick() {
    }

    /** The current tick. */
    static long now() {
        return now;
    }

    /** Looks at the chunks of a world each tick from now on. */
    static void watch(LiveChunks chunks) {
        OPEN.add(chunks);
    }

    /** Starts a tick. Runs before the tasks of plugins. */
    public static void start(long tick) {
        now = tick;
        MinecraftServer.currentTick = (int) tick;
        OPEN.removeIf(chunks -> !chunks.open());
        OPEN.forEach(LiveChunks::settle);
    }

    /** Writes every edit that still waits. Runs when the server stops. */
    public static void finish() {
        OPEN.removeIf(chunks -> !chunks.open());
        OPEN.forEach(LiveChunks::settleAll);
    }
}

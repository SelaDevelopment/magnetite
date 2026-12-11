package dev.magnetite.bridge.server;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import org.bukkit.World;

/** Records sync chunk loads like Paper SyncLoadFinder, only with paper.debug-sync-loads on. */
public final class SyncLoadFinder {

    /** True when the startup flag turned recording on. */
    public static final boolean ENABLED = Boolean.getBoolean("paper.debug-sync-loads");

    private static final Map<World, Map<Trace, Info>> SYNC_LOADS = new LinkedHashMap<>();

    private SyncLoadFinder() {
    }

    // A stack trace that compares by its frames.
    private record Trace(StackTraceElement[] frames) {
        @Override
        public boolean equals(Object other) {
            return other instanceof Trace t && Arrays.equals(frames, t.frames);
        }

        @Override
        public int hashCode() {
            return Arrays.hashCode(frames);
        }

        @Override
        public String toString() {
            return Arrays.toString(frames);
        }
    }

    // How often one trace loaded, in total and per chunk.
    private static final class Info {
        private int times;
        private final Map<Long, Integer> coordinates = new LinkedHashMap<>();
    }

    /** Records a request for a chunk when recording is on and the chunk is not loaded. */
    public static void check(World world, int x, int z) {
        if (ENABLED && !world.isChunkLoaded(x, z)) {
            logSyncLoad(world, x, z);
        }
    }

    /** Records one synchronous chunk load with the stack of the calling thread. */
    public static synchronized void logSyncLoad(World world, int x, int z) {
        if (!ENABLED) {
            return;
        }
        Trace trace = new Trace(Thread.currentThread().getStackTrace());
        Info info = SYNC_LOADS.computeIfAbsent(world, w -> new HashMap<>()).computeIfAbsent(trace, t -> new Info());
        info.times++;
        info.coordinates.merge(((long) z << 32) | (x & 0xFFFFFFFFL), 1, Integer::sum);
    }

    /** Forgets every recorded load. */
    public static synchronized void clear() {
        SYNC_LOADS.clear();
    }

    /** Writes the records like Paper, per world the traces by how often they loaded. */
    public static synchronized JsonObject serialize() {
        JsonObject out = new JsonObject();
        JsonArray worlds = new JsonArray();
        for (Map.Entry<World, Map<Trace, Info>> world : SYNC_LOADS.entrySet()) {
            JsonObject data = new JsonObject();
            data.addProperty("name", world.getKey().getName());
            List<Map.Entry<Trace, Info>> traces = new ArrayList<>(world.getValue().entrySet());
            traces.sort((a, b) -> Integer.compare(b.getValue().times, a.getValue().times));
            JsonArray stacktraces = new JsonArray();
            for (Map.Entry<Trace, Info> entry : traces) {
                JsonObject trace = new JsonObject();
                trace.addProperty("times", entry.getValue().times);
                JsonArray frames = new JsonArray();
                for (StackTraceElement frame : entry.getKey().frames()) {
                    frames.add(String.valueOf(frame));
                }
                trace.add("stacktrace", frames);
                JsonArray coordinates = new JsonArray();
                for (Map.Entry<Long, Integer> c : entry.getValue().coordinates.entrySet()) {
                    JsonObject coordinate = new JsonObject();
                    coordinate.addProperty("times", c.getValue());
                    coordinate.addProperty("x", (int) (long) c.getKey());
                    coordinate.addProperty("z", (int) (c.getKey() >> 32));
                    coordinates.add(coordinate);
                }
                trace.add("coordinates", coordinates);
                stacktraces.add(trace);
            }
            data.add("stacktraces", stacktraces);
            worlds.add(data);
        }
        out.add("worlds", worlds);
        return out;
    }
}

package dev.magnetite.bridge.generator;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.HashMap;
import java.util.Map;
import org.bukkit.Material;
import org.jspecify.annotations.Nullable;

/** The block entity type of each block that has one, read from Rust once. */
public final class TileKinds {

    // Table sub operation that lists blocks with their block entity type.
    private static final int BLOCK_ENTITIES = 1;

    private static volatile @Nullable Map<String, String> kinds;

    private TileKinds() {
    }

    /** Returns the block entity type of a block. */
    public static @Nullable String of(Material block) {
        Map<String, String> k = kinds;
        if (k == null) {
            k = read();
            if (!k.isEmpty()) {
                kinds = k;
            }
        }
        return k.get(block.getKey().toString());
    }

    private static Map<String, String> read() {
        Map<String, String> out = new HashMap<>();
        HostCall.Result r = HostCall.call(HostCall.TABLE, 0, new Wire.Writer().i32(BLOCK_ENTITIES).toBytes());
        if (r.ok()) {
            Wire.Reader in = r.reader();
            int n = in.i32();
            for (int i = 0; i < n; i++) {
                out.put(in.text(), in.text());
            }
        }
        return out;
    }
}

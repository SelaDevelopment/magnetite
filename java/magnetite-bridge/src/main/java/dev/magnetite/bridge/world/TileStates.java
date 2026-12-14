package dev.magnetite.bridge.world;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.tile.TileTypes;
import java.util.Map;
import org.jspecify.annotations.Nullable;

/** Block entity data of a state, read on first use and written back by update. */
final class TileStates {

    // The answer for a position without a block entity.
    private static final int NONE = -1;

    private final int world;
    private final int[] at;
    private final boolean placed;
    private @Nullable String kind;
    private Map<String, Object> data = Nbt.compound();
    private Map<String, Object> original = Nbt.compound();
    private boolean loaded;
    private boolean unread;
    private boolean dirty;
    private boolean replace;

    /** Starts with the block entity type of the block, whose data is only in the world when it is placed. */
    TileStates(int world, int x, int y, int z, @Nullable String kind, boolean placed) {
        this.world = world;
        this.at = new int[] {x, y, z};
        this.kind = kind;
        this.placed = placed;
    }

    private HostCall.Result read() {
        return HostCall.call(HostCall.BLOCK_ENTITY_GET, world,
                new Wire.Writer().i32(at[0]).i32(at[1]).i32(at[2]).toBytes());
    }

    private void load() {
        if (loaded) {
            return;
        }
        loaded = true;
        if (!placed || kind == null) {
            return;
        }
        HostCall.Result r = read();
        if (!r.ok()) {
            unread = r.code() != NONE;
            return;
        }
        Wire.Reader in = r.reader();
        // The block of a state taken before it was gone may be another one by now.
        if (kind.equals(in.text())) {
            data = Nbt.decodeCompound(in.bytes());
            original = Nbt.decodeCompound(Nbt.encode(data));
        }
    }

    // Copies the fields the plugin changed or removed onto the current data, the rest stays.
    @SuppressWarnings("unchecked")
    private static void merge(Map<String, Object> fresh, Map<String, Object> before, Map<String, Object> edited) {
        before.keySet().stream().filter(key -> !edited.containsKey(key)).forEach(fresh::remove);
        edited.forEach((key, now) -> {
            Object was = before.get(key);
            if (Nbt.same(was, now)) {
                return;
            }
            if (now instanceof Map<?, ?> m && fresh.get(key) instanceof Map<?, ?> f) {
                merge((Map<String, Object>) f, was instanceof Map<?, ?> w ? (Map<String, Object>) w : Nbt.compound(),
                        (Map<String, Object>) m);
            } else {
                fresh.put(key, now);
            }
        });
    }

    /** Writes changed data back to the block entity, or all of it to a block that was another one before. */
    void flush(@Nullable String now, boolean whole) {
        if (kind == null || !kind.equals(now) || !dirty && !whole) {
            return;
        }
        load();
        if (unread) {
            return;
        }
        Map<String, Object> out = Nbt.decodeCompound(Nbt.encode(data));
        // A state copied to another block writes its data whole there.
        if (!replace && !whole) {
            HostCall.Result r = read();
            if (r.ok()) {
                Wire.Reader in = r.reader();
                in.text();
                out = Nbt.decodeCompound(in.bytes());
                merge(out, original, data);
            } else if (r.code() != NONE) {
                return;
            }
        }
        TileTypes.settle(out);
        HostCall.call(HostCall.BLOCK_ENTITY_SET, world,
                new Wire.Writer().i32(at[0]).i32(at[1]).i32(at[2]).text(kind).bytes(Nbt.encode(out)).toBytes());
        original = Nbt.decodeCompound(Nbt.encode(data));
        dirty = false;
        replace = false;
    }

    /** Copies the loaded data so a copy of the state keeps its own changes. */
    void copyInto(TileStates to) {
        load();
        to.loaded = true;
        to.unread = unread;
        to.dirty = dirty;
        to.replace = replace;
        to.kind = kind;
        to.data = Nbt.decodeCompound(Nbt.encode(data));
        to.original = Nbt.decodeCompound(Nbt.encode(original));
    }

    /** Copies the data to a state of another block, whose update then writes all of it. */
    void copyMoved(TileStates to) {
        copyInto(to);
        to.replace = true;
        to.dirty = to.kind != null;
    }

    /** Reads the block entity data now, so later changes of the block do not reach the state. */
    void capture() {
        load();
    }

    /** Returns the block entity data, read on first use, for callers that change it. */
    Map<String, Object> data() {
        load();
        return data;
    }

    /** Marks the data changed, so the next update writes it. */
    void changed() {
        dirty = true;
    }

    /** Returns the block entity type of the snapshot. */
    @Nullable String kind() {
        return kind;
    }

    /** Returns the snapshot data with the changes plugins made. */
    byte[] encoded() {
        return Nbt.encode(data());
    }

    /** Takes the data read with a block entity list, so no host call is needed. */
    void preload(String type, byte[] nbt) {
        loaded = true;
        kind = type;
        data = Nbt.decodeCompound(nbt);
        original = Nbt.decodeCompound(nbt);
    }
}

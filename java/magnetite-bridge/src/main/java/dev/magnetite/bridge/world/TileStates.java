package dev.magnetite.bridge.world;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.tile.TileTypes;
import java.util.Map;
import org.jspecify.annotations.Nullable;

/** Block entity data of a state. */
final class TileStates {

    // The answer for a position without a block entity.
    private static final int NONE = -1;

    private final int world;
    private final int[] at;
    private final boolean placed;
    private @Nullable String kind;
    private Map<String, Object> data = Nbt.compound();
    private boolean loaded;
    private boolean unread;

    /** Starts with the block entity type of the block. */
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
        }
    }

    /** Writes the data of the state to the block entity. */
    void flush(@Nullable String now) {
        if (kind == null || !kind.equals(now)) {
            return;
        }
        load();
        if (unread) {
            return;
        }
        Map<String, Object> out = Nbt.decodeCompound(Nbt.encode(data));
        TileTypes.settle(out);
        HostCall.call(HostCall.BLOCK_ENTITY_SET, world,
                new Wire.Writer().i32(at[0]).i32(at[1]).i32(at[2]).text(kind).bytes(Nbt.encode(out)).toBytes());
    }

    /** Copies the loaded data so a copy of the state keeps its own changes. */
    void copyInto(TileStates to) {
        load();
        to.loaded = true;
        to.unread = unread;
        to.kind = kind;
        to.data = Nbt.decodeCompound(Nbt.encode(data));
    }

    /** Reads the block entity data now. */
    void capture() {
        load();
    }

    /** Returns the block entity data. */
    Map<String, Object> data() {
        load();
        return data;
    }

    /** Returns the block entity type of the snapshot. */
    @Nullable String kind() {
        return kind;
    }

    /** Returns the snapshot data with the changes plugins made. */
    byte[] encoded() {
        return Nbt.encode(data());
    }

    /** Takes the data read with a block entity list. */
    void preload(String type, byte[] nbt) {
        loaded = true;
        kind = type;
        data = Nbt.decodeCompound(nbt);
    }
}

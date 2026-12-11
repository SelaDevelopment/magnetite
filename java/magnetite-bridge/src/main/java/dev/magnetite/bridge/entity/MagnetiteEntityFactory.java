package dev.magnetite.bridge.entity;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import org.bukkit.entity.EntityFactory;
import org.bukkit.entity.EntitySnapshot;

/** Makes entity snapshots from SNBT text like CraftEntityFactory, parsed by Rust. */
public final class MagnetiteEntityFactory implements EntityFactory {

    /** The one factory of the server. */
    public static final MagnetiteEntityFactory INSTANCE = new MagnetiteEntityFactory();

    // Op 139 kind that parses SNBT.
    private static final int SNBT = 8;

    private MagnetiteEntityFactory() {
    }

    @Override
    public EntitySnapshot createEntitySnapshot(String input) {
        Preconditions.checkArgument(input != null, "Input string cannot be null");
        HostCall.Result r = HostCall.call(HostCall.ENTITY_STATE, 0,
                new Wire.Writer().i32(SNBT).i32(-1).text(input).toBytes());
        if (!r.ok()) {
            throw new IllegalArgumentException("Could not parse Entity: " + input);
        }
        MagnetiteEntitySnapshot snapshot = MagnetiteEntitySnapshot.fromTag(Nbt.decodeCompound(r.reader().bytes()));
        if (snapshot == null) {
            throw new IllegalArgumentException("Could not parse Entity: " + input);
        }
        return snapshot;
    }
}

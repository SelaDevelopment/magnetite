package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import io.netty.buffer.Unpooled;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.protocol.game.ClientboundSetEntityDataPacket;
import net.minecraft.network.syncher.EntityDataAccessor;
import net.minecraft.network.syncher.EntityDataSerializer;
import net.minecraft.network.syncher.EntityDataSerializers;
import net.minecraft.network.syncher.SynchedEntityData;
import net.minecraft.world.entity.Pose;

/** The synched data of a player, kept level with Rust. */
public final class SyncedData {

    private static final int ENTITY_DATA = 164;

    private final SynchedEntityData data;
    private final Map<Integer, SynchedEntityData.DataValue<?>> known = new HashMap<>();
    private byte[] last = {};

    /** Wraps data that holds the defaults. */
    public SyncedData(SynchedEntityData data) {
        this.data = data;
    }

    /** Defines the values every entity has, whose own accessors are private. */
    public static void defineShared(SynchedEntityData.Builder builder, int maxAir) {
        define(builder, 0, EntityDataSerializers.BYTE, (byte) 0);
        define(builder, 1, EntityDataSerializers.INT, maxAir);
        define(builder, 2, EntityDataSerializers.OPTIONAL_COMPONENT, Optional.empty());
        define(builder, 3, EntityDataSerializers.BOOLEAN, false);
        define(builder, 4, EntityDataSerializers.BOOLEAN, false);
        define(builder, 5, EntityDataSerializers.BOOLEAN, false);
        define(builder, 6, EntityDataSerializers.POSE, Pose.STANDING);
        define(builder, 7, EntityDataSerializers.INT, 0);
    }

    private static <T> void define(SynchedEntityData.Builder builder, int id, EntityDataSerializer<T> type, T value) {
        builder.define(new EntityDataAccessor<>(id, type), value);
    }

    /** Takes over what Rust changed since the last call, so values a plugin set stay until then. */
    public SynchedEntityData refresh(int entityId) {
        HostCall.Result r = HostCall.call(ENTITY_DATA, 0, new Wire.Writer().i32(entityId).toBytes());
        byte[] body = r.ok() ? r.reader().bytes() : last;
        if (!Arrays.equals(body, last)) {
            last = body;
            RegistryFriendlyByteBuf in = new RegistryFriendlyByteBuf(
                    Unpooled.wrappedBuffer(body), VanillaRuntime.registries());
            in.readVarInt();
            List<SynchedEntityData.DataValue<?>> now =
                    ClientboundSetEntityDataPacket.STREAM_CODEC.decode(in).packedItems();
            List<SynchedEntityData.DataValue<?>> changed =
                    now.stream().filter(v -> !v.equals(known.get(v.id()))).toList();
            changed.forEach(v -> known.put(v.id(), v));
            data.assignValues(changed);
        }
        return data;
    }
}

package dev.magnetite.bridge.server;

import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetiteMob;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.world.MagnetiteBlock;
import dev.magnetite.bridge.world.MagnetiteWorld;
import dev.magnetite.bridge.world.StateBlockData;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Proxy;
import org.bukkit.Location;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.block.BlockState;
import org.bukkit.block.data.BlockData;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.Item;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** Reads a payload of the hook events, which starts with the world index. */
final class EventIn {

    final MagnetiteServer server;
    final Wire.Reader in;
    final int dim;
    final MagnetiteWorld world;

    EventIn(MagnetiteServer server, byte[] payload) {
        this.server = server;
        this.in = new Wire.Reader(payload);
        this.dim = in.i32();
        this.world = server.world(dim);
    }

    int i32() {
        return in.i32();
    }

    long i64() {
        return in.i64();
    }

    double f64() {
        return Double.longBitsToDouble(in.i64());
    }

    boolean flag() {
        return in.i32() != 0;
    }

    String text() {
        return in.text();
    }

    boolean hasMore() {
        return in.hasMore();
    }

    MagnetiteBlock block() {
        return new MagnetiteBlock(world, in.i32(), in.i32(), in.i32());
    }

    // A state of the block that holds the given state id instead of the one in the world.
    BlockState state(Block block, int state) {
        return MagnetiteBlock.pending(world, block.getX(), block.getY(), block.getZ(), state).getState();
    }

    BlockState blockState() {
        MagnetiteBlock at = block();
        return state(at, in.i32());
    }

    // The data of a state id, the plain data of its block type when the state table lacks it.
    BlockData data(int state) {
        BlockData data = StateBlockData.ofState(state);
        return data != null ? data : MagnetiteBlock.pending(world, 0, 0, 0, state).getBlockData();
    }

    double[] vec() {
        return new double[] {f64(), f64(), f64()};
    }

    Location location() {
        double[] at = vec();
        return new Location(world, at[0], at[1], at[2]);
    }

    // A location with yaw and pitch as doubles after the position.
    Location rotated() {
        double[] at = vec();
        return new Location(world, at[0], at[1], at[2], (float) f64(), (float) f64());
    }

    ItemStack item() {
        ItemStack stack = ItemCodec.decode(in.bytes());
        return stack == null ? ItemStack.empty() : stack;
    }

    // An entity reference. Online players come from the registry, others live or as a snapshot.
    @Nullable Entity entity() {
        int id = in.i32();
        String type = in.text();
        double[] at = vec();
        if (type.isEmpty()) {
            return null;
        }
        if (type.equals("minecraft:player")) {
            return player(id);
        }
        return MagnetiteMob.ref(id, type, world, at);
    }

    @Nullable MagnetitePlayer player(int id) {
        return id < 0 ? null : server.players().getOrCreate(id);
    }

    // An online player or a known entity by id alone.
    @Nullable Entity byId(int id) {
        if (id < 0) {
            return null;
        }
        MagnetitePlayer p = server.players().get(id);
        return p != null ? p : MagnetiteMob.byId(id);
    }

    static BlockFace face(int id) {
        return switch (id) {
            case 0 -> BlockFace.DOWN;
            case 1 -> BlockFace.UP;
            case 2 -> BlockFace.NORTH;
            case 3 -> BlockFace.SOUTH;
            case 4 -> BlockFace.WEST;
            default -> BlockFace.EAST;
        };
    }

    static <E extends Enum<E>> E named(Class<E> type, String name, E fallback) {
        try {
            return Enum.valueOf(type, name);
        } catch (IllegalArgumentException e) {
            return fallback;
        }
    }

    // The result writer with the flag byte.
    static Wire.Writer result(boolean cancelled, int bits) {
        return new Wire.Writer().raw(new byte[] {(byte) ((cancelled ? 1 : 0) | bits)});
    }

    static Wire.Writer result(boolean cancelled) {
        return result(cancelled, 0);
    }

    static Wire.Writer dbl(Wire.Writer w, double v) {
        return w.i64(Double.doubleToLongBits(v));
    }

    static int stateOf(BlockState state) {
        return StateBlockData.stateOf(state.getBlockData());
    }

    // An item entity view over an entity, holding the stack the event is about.
    static Item itemEntity(@Nullable Entity base, ItemStack stack) {
        ItemStack[] held = {stack};
        return (Item) Proxy.newProxyInstance(Item.class.getClassLoader(), new Class<?>[] {Item.class},
                (proxy, method, args) -> {
                    switch (method.getName()) {
                        case "getItemStack" -> {
                            return held[0];
                        }
                        case "setItemStack" -> {
                            held[0] = (ItemStack) args[0];
                            return null;
                        }
                        case "getType" -> {
                            return EntityType.ITEM;
                        }
                        case "hashCode" -> {
                            return System.identityHashCode(proxy);
                        }
                        case "equals" -> {
                            return proxy == args[0];
                        }
                        case "toString" -> {
                            return "EventItem{" + held[0] + "}";
                        }
                        default -> {
                            if (base == null) {
                                throw new UnsupportedOperationException("Item." + method.getName());
                            }
                            try {
                                return method.invoke(base, args);
                            } catch (InvocationTargetException e) {
                                throw e.getCause();
                            }
                        }
                    }
                });
    }
}

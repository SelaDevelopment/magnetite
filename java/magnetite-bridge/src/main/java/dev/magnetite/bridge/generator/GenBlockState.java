package dev.magnetite.bridge.generator;

import dev.magnetite.bridge.inventory.TileInventories;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.tile.TileAccess;
import dev.magnetite.bridge.tile.TileTypes;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.Map;
import java.util.Objects;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.World;
import org.bukkit.block.BlockState;
import org.bukkit.block.data.BlockData;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.inventory.ItemStack;
import org.bukkit.metadata.MetadataValue;
import org.jspecify.annotations.Nullable;

/** A block snapshot in a limited region with block entity data, written back by update. */
@SuppressWarnings({"deprecation", "removal"})
final class GenBlockState implements InvocationHandler {

    private final GenLimitedRegion region;
    private final int x;
    private final int y;
    private final int z;
    private int state;
    private RegionStore.@Nullable Tile tile;
    private @Nullable Inventory inventory;
    private @Nullable Object proxy;
    private final Access access = new Access();

    private GenBlockState(GenLimitedRegion region, int x, int y, int z, int state, RegionStore.@Nullable Tile tile) {
        this.region = region;
        this.x = x;
        this.y = y;
        this.z = z;
        this.state = state;
        this.tile = tile;
    }

    /** Takes a snapshot of a block of the region. */
    static BlockState of(GenLimitedRegion region, int x, int y, int z, int state, RegionStore.@Nullable Tile tile) {
        GenBlockState handler = new GenBlockState(region, x, y, z, state, tile);
        Class<?>[] interfaces = {TileTypes.shape(region.blocks().tileKind(state))};
        Object proxy = Proxy.newProxyInstance(BlockState.class.getClassLoader(), interfaces, handler);
        handler.proxy = proxy;
        return (BlockState) proxy;
    }

    /** Returns the handler behind a state of this kind, null for other states. */
    static @Nullable GenBlockState handlerOf(Object state) {
        return Proxy.isProxyClass(state.getClass()) && Proxy.getInvocationHandler(state) instanceof GenBlockState g
                ? g : null;
    }

    /** Returns the state id of the snapshot. */
    int state() {
        return state;
    }

    /** Returns the block entity data with container slots written in, or null. */
    RegionStore.@Nullable Tile tile() {
        RegionStore.Tile t = tile;
        String kind = region.blocks().tileKind(state);
        if (kind == null) {
            return null;
        }
        if (t == null || !t.kind.equals(kind)) {
            t = new RegionStore.Tile(kind, Nbt.compound(), null);
            tile = t;
        }
        Inventory inv = inventory;
        if (inv != null) {
            ItemStack[] items = new ItemStack[inv.getSize()];
            for (int i = 0; i < items.length; i++) {
                ItemStack s = inv.getItem(i);
                items[i] = s == null ? ItemStack.empty() : s.clone();
            }
            t.items = items;
        }
        return t;
    }

    // Whether the slots of a block entity are kept next to its data.
    private static boolean slotted(@Nullable String kind) {
        return kind != null && switch (kind) {
            case "minecraft:chest", "minecraft:trapped_chest", "minecraft:barrel", "minecraft:shulker_box",
                    "minecraft:dispenser", "minecraft:dropper", "minecraft:crafter", "minecraft:hopper",
                    "minecraft:brewing_stand", "minecraft:furnace", "minecraft:smoker", "minecraft:blast_furnace" ->
                true;
            default -> false;
        };
    }

    private @Nullable Inventory slots(String kind, @Nullable InventoryHolder holder) {
        Inventory known = inventory;
        if (known != null) {
            return known;
        }
        Inventory inv = TileInventories.menu(kind, holder);
        RegionStore.Tile t = tile;
        if (inv != null && t != null && t.items != null) {
            for (int i = 0; i < t.items.length && i < inv.getSize(); i++) {
                inv.setItem(i, t.items[i]);
            }
        }
        inventory = inv;
        return inv;
    }

    private Map<String, Object> data() {
        RegionStore.Tile t = tile();
        if (t == null) {
            throw new UnsupportedOperationException(region.blocks().material(state) + " has no block entity");
        }
        return t.data;
    }

    /** The block entity of this state as the code of its type sees it, nothing acts before the chunk is done. */
    private final class Access extends TileAccess {

        private @Nullable Inventory saved;

        @Override
        protected BlockState state() {
            return (BlockState) Objects.requireNonNull(proxy, "state");
        }

        @Override
        protected Map<String, Object> data() {
            return GenBlockState.this.data();
        }

        @Override
        protected void changed() {
        }

        @Override
        protected BlockData block() {
            return region.blocks().data(state);
        }

        @Override
        protected void block(BlockData changed) {
            state = region.blocks().state(changed);
        }

        @Override
        protected World world() {
            return region.getWorld();
        }

        @Override
        protected int x() {
            return x;
        }

        @Override
        protected int y() {
            return y;
        }

        @Override
        protected int z() {
            return z;
        }

        @Override
        protected boolean placed() {
            return true;
        }

        @Override
        protected int live() {
            return -1;
        }

        // Containers keep their slots next to the data, blocks that hold single items have them inside.
        @Override
        protected @Nullable Inventory inventory(boolean snapshot) {
            InventoryHolder holder = state() instanceof InventoryHolder h ? h : null;
            String kind = region.blocks().tileKind(state);
            if (saved == null && kind != null) {
                saved = slotted(kind) ? slots(kind, holder)
                        : TileInventories.saved(kind, this::data, this::changed, holder);
            }
            return saved;
        }
    }

    @Override
    public @Nullable Object invoke(Object self, Method method, Object @Nullable [] args) throws Throwable {
        Object[] a = args == null ? new Object[0] : args;
        switch (method.getName()) {
            case "getBlockData" -> {
                return region.blocks().data(state);
            }
            case "setBlockData" -> {
                state = region.blocks().state((BlockData) a[0]);
                return null;
            }
            case "getType" -> {
                return region.blocks().material(state);
            }
            case "setType" -> {
                int s = region.blocks().state((Material) a[0]);
                if (s < 0) {
                    throw new IllegalArgumentException(a[0] + " is not a block");
                }
                state = s;
                return null;
            }
            case "getX" -> {
                return x;
            }
            case "getY" -> {
                return y;
            }
            case "getZ" -> {
                return z;
            }
            case "getWorld" -> {
                return region.getWorld();
            }
            case "getLocation" -> {
                if (a.length == 1 && a[0] instanceof Location into) {
                    into.setWorld(region.getWorld());
                    into.set(x, y, z);
                    return into;
                }
                return new Location(region.getWorld(), x, y, z);
            }
            case "isPlaced" -> {
                return true;
            }
            case "update" -> {
                region.setBlockState(x, y, z, (BlockState) self);
                return true;
            }
            case "copy" -> {
                RegionStore.Tile t = tile();
                RegionStore.Tile own = t == null ? null : new RegionStore.Tile(t.kind,
                        Nbt.decodeCompound(Nbt.encode(t.data)),
                        t.items == null ? null : t.items.clone());
                BlockState copy = of(region, x, y, z, state, own);
                access.copyNotes(Objects.requireNonNull(handlerOf(copy)).access);
                return copy;
            }
            case "getPersistentDataContainer" -> {
                return access.container();
            }
            case "isSnapshot" -> {
                return true;
            }
            case "getHolder" -> {
                return self;
            }
            case "hashCode" -> {
                return System.identityHashCode(self);
            }
            case "equals" -> {
                return self == a[0];
            }
            case "toString" -> {
                return "GenBlockState{" + region.blocks().material(state) + " at " + x + "," + y + "," + z + "}";
            }
            case "hasMetadata" -> {
                return false;
            }
            case "getMetadata" -> {
                // A structure block has a text of the same name without a key.
                return a.length == 0 ? TileTypes.call(access, "getMetadata", a) : new ArrayList<MetadataValue>();
            }
            case "setMetadata" -> {
                return a.length == 1 ? TileTypes.call(access, "setMetadata", a) : null;
            }
            case "removeMetadata" -> {
                return null;
            }
            default -> {
                if (method.isDefault()) {
                    return InvocationHandler.invokeDefault(self, method, a);
                }
                Object r = TileTypes.call(access, method.getName(), a);
                if (r != TileTypes.UNHANDLED) {
                    return r;
                }
                throw new UnsupportedOperationException("BlockState." + method.getName()
                        + " is not supported in a limited region");
            }
        }
    }
}

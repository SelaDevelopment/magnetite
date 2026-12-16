package dev.magnetite.bridge.world;

import dev.magnetite.bridge.Forwarding;
import dev.magnetite.bridge.entity.Authlib;
import dev.magnetite.bridge.entity.AuthlibProfiles;
import dev.magnetite.bridge.generator.TileKinds;
import dev.magnetite.bridge.inventory.TileInventories;
import dev.magnetite.bridge.registry.Unimplemented;
import dev.magnetite.bridge.tile.TileAccess;
import dev.magnetite.bridge.tile.TileTypes;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.Map;
import java.util.Objects;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.World;
import org.bukkit.block.BlockState;
import org.bukkit.block.Skull;
import org.bukkit.block.data.BlockData;
import org.bukkit.entity.Entity;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.inventory.ItemStack;
import org.bukkit.material.MaterialData;
import org.bukkit.metadata.MetadataValue;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** A snapshot of a block. */
@SuppressWarnings({"deprecation", "removal"})
final class MagnetiteBlockState implements InvocationHandler {

    private final MagnetiteBlock block;
    private BlockData data;
    private @Nullable Object proxy;
    private final TileStates tile;
    private final boolean placed;
    private final Access access = new Access();

    private MagnetiteBlockState(MagnetiteBlock block, BlockData data, boolean placed) {
        this.block = block;
        this.data = data;
        this.placed = placed;
        this.tile = new TileStates(block.rustWorld(), block.getX(), block.getY(), block.getZ(),
                TileKinds.of(data.getMaterial()), placed);
    }

    /** Creates a state that belongs to no block. */
    static BlockState detached(MagnetiteWorld world, BlockData data) {
        return ready(create(new MagnetiteBlock(world, 0, 0, 0), data, false));
    }

    /** Creates the state a placed block had before it was gone. */
    static BlockState lost(MagnetiteBlock block, BlockData data) {
        return ready(create(block, data, true));
    }

    /** Creates a state of no block at a position with block entity data. */
    static BlockState unplaced(MagnetiteWorld world, int x, int y, int z, BlockData data, @Nullable String kind,
            byte @Nullable [] nbt) {
        BlockState state = create(new MagnetiteBlock(world, x, y, z), data, false);
        if (kind != null && nbt != null) {
            handler(state).tile.preload(kind, nbt);
        }
        return ready(state);
    }

    private static BlockState create(MagnetiteBlock block, BlockData data, boolean placed) {
        MagnetiteBlockState handler = new MagnetiteBlockState(block, data, placed);
        Class<? extends BlockState> shape = TileTypes.shape(TileKinds.of(data.getMaterial()));
        // Heads are the CraftBukkit shaped class plugins reflect on with Mojang authlib.
        Object proxy = shape == Skull.class && Authlib.present()
                ? AuthlibProfiles.skull(handler)
                : Proxy.newProxyInstance(BlockState.class.getClassLoader(), new Class<?>[] {shape}, handler);
        handler.proxy = proxy;
        return (BlockState) proxy;
    }

    // Fills the reflected fields of a state once its block entity data is in place.
    private static BlockState ready(BlockState state) {
        if (state instanceof Forwarding forwarding) {
            forwarding.refresh();
        }
        return state;
    }

    /** Takes a snapshot of a block. */
    static BlockState of(MagnetiteBlock block) {
        BlockData data = block.getBlockData();
        BlockState state = create(block, data, true);
        // The block entity data is copied when the state is taken.
        handler(state).tile.capture();
        return ready(state);
    }

    /** Takes a snapshot of a block whose block entity data was read with a chunk list. */
    static BlockState of(MagnetiteBlock block, WorldData.Tile tile) {
        BlockState state = create(block, block.getBlockData(), true);
        handler(state).tile.preload(tile.kind(), tile.data());
        return ready(state);
    }

    /** Returns the block entity snapshot of a state. */
    static @Nullable TileSnapshot snapshot(BlockState state) {
        MagnetiteBlockState h = handlerOf(state);
        if (h == null) {
            return null;
        }
        String kind = h.tile.kind();
        if (kind == null) {
            return null;
        }
        return new TileSnapshot(kind, h.tile.encoded(), StateBlockData.stateOf(h.data));
    }

    private static MagnetiteBlockState handler(Object state) {
        return Objects.requireNonNull(handlerOf(state), "a Magnetite block state");
    }

    // The handler behind a proxy state or a real class that stands in for one.
    private static @Nullable MagnetiteBlockState handlerOf(Object state) {
        if (state instanceof Forwarding f) {
            return f.backing() instanceof MagnetiteBlockState h ? h : null;
        }
        return Proxy.isProxyClass(state.getClass()) && Proxy.getInvocationHandler(state) instanceof MagnetiteBlockState h
                ? h : null;
    }

    /** The block entity of this state as the code of its type sees it. */
    private final class Access extends TileAccess {

        private @Nullable Inventory live;
        private @Nullable Inventory saved;

        @Override
        protected BlockState state() {
            return (BlockState) Objects.requireNonNull(proxy, "state");
        }

        @Override
        protected Map<String, Object> data() {
            return tile.data();
        }

        @Override
        protected void changed() {
            tile.changed();
        }

        @Override
        protected BlockData block() {
            return data.clone();
        }

        @Override
        protected void block(BlockData changed) {
            data = changed.clone();
        }

        @Override
        protected World world() {
            return block.getWorld();
        }

        @Override
        protected int x() {
            return block.getX();
        }

        @Override
        protected int y() {
            return block.getY();
        }

        @Override
        protected int z() {
            return block.getZ();
        }

        @Override
        protected boolean placed() {
            return placed;
        }

        @Override
        protected int live() {
            return block.rustWorld();
        }

        // A container that is gone from the world still has the one of the snapshot.
        @Override
        protected @Nullable Inventory inventory(boolean snapshot) {
            InventoryHolder holder = state() instanceof InventoryHolder h ? h : null;
            if (!snapshot) {
                if (live == null) {
                    live = TileInventories.live(block.world(), x(), y(), z(), holder);
                }
                if (live != null) {
                    return live;
                }
            }
            String kind = tile.kind();
            if (saved == null && kind != null) {
                saved = TileInventories.saved(kind, this::data, this::changed, holder);
            }
            return saved;
        }
    }

    // A block of another type by now is only replaced when forced.
    private boolean update(boolean force, boolean physics) {
        if (!placed) {
            return false;
        }
        boolean other = block.getType() != data.getMaterial();
        if (other && !force) {
            return false;
        }
        block.setBlockData(data, physics);
        tile.flush(TileKinds.of(data.getMaterial()), other);
        if (tile.kind() != null) {
            TileTypes.updated(access);
        }
        return true;
    }

    // The data must be of the class the legacy material uses.
    private void setLegacy(MaterialData legacy) {
        Material mat = LegacyData.legacyOf(data.getMaterial());
        Class<?> shape = mat.getData();
        if (shape != null && legacy.getClass() != shape && legacy.getClass() != MaterialData.class) {
            throw new IllegalArgumentException("Provided data is not of type " + shape.getName() + ", found "
                    + legacy.getClass().getName());
        }
        data = LegacyData.blockData(legacy.getItemType(), legacy.getData());
    }

    // World facts of a state need a placed state.
    private void requirePlaced() {
        if (!placed) {
            throw new IllegalStateException("The blockState must be placed to call this method");
        }
    }

    @Override
    public @Nullable Object invoke(Object self, Method method, Object @Nullable [] args) throws Throwable {
        Object[] a = args == null ? new Object[0] : args;
        switch (method.getName()) {
            case "getBlock" -> {
                requirePlaced();
                return block;
            }
            case "getBlockData" -> {
                return data.clone();
            }
            case "setBlockData" -> {
                data = ((BlockData) a[0]).clone();
                return null;
            }
            case "getType" -> {
                return data.getMaterial();
            }
            case "setType" -> {
                data = StateBlockData.ofMaterial((Material) a[0]);
                return null;
            }
            case "getData" -> {
                // The legacy material of the block with the data of the state.
                return LegacyData.legacyOf(data.getMaterial()).getNewData(LegacyData.rawData(data));
            }
            case "setData" -> {
                setLegacy((MaterialData) a[0]);
                return null;
            }
            case "getRawData" -> {
                return LegacyData.rawData(data);
            }
            case "setRawData" -> {
                data = LegacyData.blockData(data.getMaterial(), (Byte) a[0]);
                return null;
            }
            case "getX" -> {
                return block.getX();
            }
            case "getY" -> {
                return block.getY();
            }
            case "getZ" -> {
                return block.getZ();
            }
            case "getWorld" -> {
                requirePlaced();
                return block.getWorld();
            }
            case "getChunk" -> {
                requirePlaced();
                return block.getChunk();
            }
            case "getLocation" -> {
                return a.length == 0 ? block.getLocation() : block.getLocation((Location) a[0]);
            }
            case "isPlaced" -> {
                return placed;
            }
            case "update" -> {
                return update(a.length > 0 && (Boolean) a[0], a.length < 2 || (Boolean) a[1]);
            }
            case "copy" -> {
                if (a.length == 1 && a[0] instanceof Location to) {
                    // A copy for another block carries the full block entity data there.
                    MagnetiteWorld w = to.getWorld() instanceof MagnetiteWorld mw ? mw
                            : (MagnetiteWorld) block.getWorld();
                    MagnetiteBlock at = new MagnetiteBlock(w, to.getBlockX(), to.getBlockY(), to.getBlockZ());
                    BlockState moved = create(at, data.clone(), to.getWorld() != null);
                    tile.copyMoved(handler(moved).tile);
                    access.copyNotes(handler(moved).access);
                    return ready(moved);
                }
                BlockState copy = create(block, data.clone(), placed);
                tile.copyInto(handler(copy).tile);
                access.copyNotes(handler(copy).access);
                return ready(copy);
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
                return block.hashCode();
            }
            case "equals" -> {
                return self == a[0];
            }
            case "toString" -> {
                return "MagnetiteBlockState{" + data.getAsString() + " at " + block.getX() + "," + block.getY() + ","
                        + block.getZ() + "}";
            }
            case "hasMetadata" -> {
                requirePlaced();
                return block.hasMetadata((String) a[0]);
            }
            case "getMetadata" -> {
                // A structure block has a text of the same name without a key.
                if (a.length == 0) {
                    return TileTypes.call(access, "getMetadata", a);
                }
                requirePlaced();
                return block.getMetadata((String) a[0]);
            }
            case "setMetadata" -> {
                if (a.length == 1) {
                    return TileTypes.call(access, "setMetadata", a);
                }
                requirePlaced();
                block.setMetadata((String) a[0], (MetadataValue) a[1]);
                return null;
            }
            case "removeMetadata" -> {
                requirePlaced();
                block.removeMetadata((String) a[0], (Plugin) a[1]);
                return null;
            }
            case "getDrops" -> {
                requirePlaced();
                ItemStack tool = a.length > 0 ? (ItemStack) a[0] : null;
                Entity by = a.length > 1 ? (Entity) a[1] : null;
                return block.getDrops(tool, by);
            }
            case "getLightLevel" -> {
                requirePlaced();
                return block.getLightLevel();
            }
            case "isCollidable" -> {
                LevelCalls.Facts f = LevelCalls.facts(data.getMaterial().getKey());
                return f != null ? f.has(LevelCalls.COLLISION) : data.getMaterial().isSolid();
            }
            case "isSuffocating" -> {
                requirePlaced();
                return LevelCalls.suffocating(StateBlockData.stateOf(data));
            }
            default -> {
                if (method.isDefault()) {
                    return InvocationHandler.invokeDefault(self, method, a);
                }
                Object r = TileTypes.call(access, method.getName(), a);
                if (r != TileTypes.UNHANDLED) {
                    return r;
                }
                throw Unimplemented.of("BlockState." + method.getName());
            }
        }
    }
}

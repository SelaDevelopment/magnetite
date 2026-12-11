package dev.magnetite.bridge.world;

import dev.magnetite.bridge.generator.TileKinds;
import dev.magnetite.bridge.inventory.BlockInventories;
import dev.magnetite.bridge.registry.Unimplemented;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.block.BlockState;
import org.bukkit.block.data.BlockData;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.metadata.MetadataValue;
import org.jspecify.annotations.Nullable;

/** A snapshot of a block, written back by update, where containers expose the live inventory. */
@SuppressWarnings({"deprecation", "removal"})
final class MagnetiteBlockState implements InvocationHandler {

    private final MagnetiteBlock block;
    private BlockData data;
    private @Nullable Inventory inventory;
    private @Nullable Object proxy;
    private final TileStates tile;
    private final boolean placed;

    private MagnetiteBlockState(MagnetiteBlock block, BlockData data, boolean placed) {
        this.block = block;
        this.data = data;
        this.placed = placed;
        this.tile = new TileStates(block.rustWorld(), block.getX(), block.getY(), block.getZ(),
                data.getMaterial().getKey().getKey());
    }

    /** Creates a state that belongs to no block, for block data that is not placed. */
    static BlockState detached(MagnetiteWorld world, BlockData data) {
        return ready(create(new MagnetiteBlock(world, 0, 0, 0), data, false));
    }

    /** Creates a state of no block at a position with block entity data, like a palette. */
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
        Class<? extends BlockState> shape = shape(data.getMaterial());
        // With Mojang authlib, heads are the CraftBukkit shaped class plugins reflect on.
        Object proxy = shape == org.bukkit.block.Skull.class && dev.magnetite.bridge.entity.Authlib.present()
                ? dev.magnetite.bridge.entity.AuthlibProfiles.skull(handler)
                : Proxy.newProxyInstance(BlockState.class.getClassLoader(), new Class<?>[] {shape}, handler);
        handler.proxy = proxy;
        return (BlockState) proxy;
    }

    // Fills the reflected fields of a state once its block entity data is in place.
    private static BlockState ready(BlockState state) {
        if (state instanceof dev.magnetite.bridge.Forwarding forwarding) {
            forwarding.refresh();
        }
        return state;
    }

    /** Takes a snapshot of a block. */
    static BlockState of(MagnetiteBlock block) {
        BlockData data = block.getBlockData();
        BlockState state = create(block, data, true);
        // Like a Paper snapshot, the block entity data is copied when the state is taken.
        if (TileKinds.of(data.getMaterial()) != null) {
            handler(state).tile.capture();
        }
        return ready(state);
    }

    /** Takes a snapshot of a block whose block entity data was read with a chunk list. */
    static BlockState of(MagnetiteBlock block, WorldData.Tile tile) {
        BlockState state = create(block, block.getBlockData(), true);
        handler(state).tile.preload(tile.kind(), tile.data());
        return ready(state);
    }

    /** Returns the block entity snapshot of a state, like CraftBlockEntityState keeps, or null. */
    static @Nullable TileSnapshot snapshot(BlockState state) {
        MagnetiteBlockState h = handlerOf(state);
        if (h == null) {
            return null;
        }
        String kind = h.tile.kind(h.placed, TileKinds.of(h.data.getMaterial()));
        if (kind == null) {
            return null;
        }
        return new TileSnapshot(kind, h.tile.encoded(), StateBlockData.stateOf(h.data));
    }

    private static MagnetiteBlockState handler(Object state) {
        return java.util.Objects.requireNonNull(handlerOf(state), "a Magnetite block state");
    }

    // The handler behind a proxy state or a real class that stands in for one.
    private static @Nullable MagnetiteBlockState handlerOf(Object state) {
        if (state instanceof dev.magnetite.bridge.Forwarding f) {
            return f.backing() instanceof MagnetiteBlockState h ? h : null;
        }
        return Proxy.isProxyClass(state.getClass()) && Proxy.getInvocationHandler(state) instanceof MagnetiteBlockState h
                ? h : null;
    }

    private static Class<? extends BlockState> shape(Material material) {
        String n = material.getKey().getKey();
        if (n.endsWith("shulker_box")) {
            return org.bukkit.block.ShulkerBox.class;
        }
        if (n.endsWith("_sign")) {
            return org.bukkit.block.Sign.class;
        }
        if ("minecraft:skull".equals(TileKinds.of(material))) {
            return org.bukkit.block.Skull.class;
        }
        return switch (n) {
            case "chest", "trapped_chest" -> org.bukkit.block.Chest.class;
            case "barrel" -> org.bukkit.block.Barrel.class;
            case "furnace" -> org.bukkit.block.Furnace.class;
            case "blast_furnace" -> org.bukkit.block.BlastFurnace.class;
            case "smoker" -> org.bukkit.block.Smoker.class;
            case "hopper" -> org.bukkit.block.Hopper.class;
            case "dispenser" -> org.bukkit.block.Dispenser.class;
            case "dropper" -> org.bukkit.block.Dropper.class;
            case "crafter" -> org.bukkit.block.Crafter.class;
            case "brewing_stand" -> org.bukkit.block.BrewingStand.class;
            case "spawner" -> org.bukkit.block.CreatureSpawner.class;
            default -> TileKinds.of(material) != null ? org.bukkit.block.TileState.class : BlockState.class;
        };
    }

    private @Nullable Inventory inventory() {
        Inventory known = inventory;
        if (known == null) {
            known = BlockInventories.of(block.rustWorld(), block.getX(), block.getY(), block.getZ(),
                    proxy instanceof InventoryHolder h ? h : null);
            inventory = known;
        }
        return known;
    }

    // Wraps an inventory as a narrower interface such as FurnaceInventory, whose slots are fixed.
    private static Object narrow(Inventory inv, Class<?> type) {
        if (type == Inventory.class || !type.isInterface() || !Inventory.class.isAssignableFrom(type)) {
            return inv;
        }
        return Proxy.newProxyInstance(type.getClassLoader(), new Class<?>[] {type}, (p, m, a) -> {
            int slot = switch (m.getName()) {
                case "getSmelting", "setSmelting" -> 0;
                case "getFuel", "setFuel" -> 1;
                case "getResult", "setResult" -> 2;
                default -> -1;
            };
            if (slot >= 0) {
                if (m.getName().startsWith("get")) {
                    return inv.getItem(slot);
                }
                inv.setItem(slot, (org.bukkit.inventory.ItemStack) a[0]);
                return null;
            }
            try {
                return m.invoke(inv, a);
            } catch (java.lang.reflect.InvocationTargetException e) {
                throw e.getCause();
            }
        });
    }

    // Like CraftBlockState setData, the data must be of the class the legacy material uses.
    private void setLegacy(org.bukkit.material.MaterialData legacy) {
        Material mat = LegacyData.legacyOf(data.getMaterial());
        Class<?> shape = mat.getData();
        if (shape != null && legacy.getClass() != shape && legacy.getClass() != org.bukkit.material.MaterialData.class) {
            throw new IllegalArgumentException("Provided data is not of type " + shape.getName() + ", found "
                    + legacy.getClass().getName());
        }
        data = LegacyData.blockData(legacy.getItemType(), legacy.getData());
    }

    // Like Paper, world facts of a state need a placed state.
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
                // Like CraftBlockState, the legacy material of the block with the data of the state.
                return LegacyData.legacyOf(data.getMaterial()).getNewData(LegacyData.rawData(data));
            }
            case "setData" -> {
                setLegacy((org.bukkit.material.MaterialData) a[0]);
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
                return block.getWorld();
            }
            case "getChunk" -> {
                return block.getChunk();
            }
            case "getLocation" -> {
                return a.length == 0 ? block.getLocation() : block.getLocation((Location) a[0]);
            }
            case "isPlaced" -> {
                return placed;
            }
            case "update" -> {
                boolean physics = a.length < 2 || (Boolean) a[1];
                if (!placed) {
                    return false;
                }
                block.setBlockData(data, physics);
                tile.flush();
                return true;
            }
            case "copy" -> {
                if (a.length == 1 && a[0] instanceof Location to) {
                    // A copy for another block carries the full block entity data there.
                    MagnetiteWorld w = to.getWorld() instanceof MagnetiteWorld mw ? mw
                            : (MagnetiteWorld) block.getWorld();
                    MagnetiteBlock at = new MagnetiteBlock(w, to.getBlockX(), to.getBlockY(), to.getBlockZ());
                    BlockState moved = create(at, data.clone(), to.getWorld() != null);
                    tile.copyMoved(handler(moved).tile);
                    return ready(moved);
                }
                BlockState copy = create(block, data.clone(), placed);
                tile.copyInto(handler(copy).tile);
                return ready(copy);
            }
            case "getPersistentDataContainer" -> {
                return tile.container();
            }
            case "isSnapshot" -> {
                return true;
            }
            case "getInventory", "getSnapshotInventory", "getBlockInventory" -> {
                Inventory inv = inventory();
                if (inv == null) {
                    throw Unimplemented.of("BlockState.getInventory for " + data.getMaterial());
                }
                return narrow(inv, method.getReturnType());
            }
            case "getHolder" -> {
                return self;
            }
            case "isLocked" -> {
                return false;
            }
            case "getLock" -> {
                return "";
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
                return false;
            }
            case "getMetadata" -> {
                return new ArrayList<MetadataValue>();
            }
            case "setMetadata", "removeMetadata" -> {
                return null;
            }
            case "getDrops" -> {
                requirePlaced();
                org.bukkit.inventory.ItemStack tool = a.length > 0 ? (org.bukkit.inventory.ItemStack) a[0] : null;
                org.bukkit.entity.Entity by = a.length > 1 ? (org.bukkit.entity.Entity) a[1] : null;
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
                if (self instanceof org.bukkit.block.Skull) {
                    Object r = SkullStates.call(tile, data, changed -> data = changed, method.getName(), a);
                    if (r != TileStates.UNHANDLED) {
                        return r;
                    }
                }
                if (tile.known()) {
                    Object r = tile.handle(method, a);
                    if (r != TileStates.UNHANDLED) {
                        return r;
                    }
                }
                if (method.isDefault()) {
                    return InvocationHandler.invokeDefault(self, method, a);
                }
                throw Unimplemented.of("BlockState." + method.getName());
            }
        }
    }
}

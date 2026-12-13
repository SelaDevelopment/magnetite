package dev.magnetite.bridge.generator;

import dev.magnetite.bridge.nbt.Nbt;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.Map;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.block.Barrel;
import org.bukkit.block.BlockState;
import org.bukkit.block.Chest;
import org.bukkit.block.CreatureSpawner;
import org.bukkit.block.Dispenser;
import org.bukkit.block.Dropper;
import org.bukkit.block.Hopper;
import org.bukkit.block.ShulkerBox;
import org.bukkit.block.data.BlockData;
import org.bukkit.entity.EntityType;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.inventory.ItemStack;
import org.bukkit.loot.LootTable;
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
        Class<?>[] interfaces = {shape(region.blocks().material(state))};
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

    private static Class<? extends BlockState> shape(Material material) {
        String n = material.getKey().getKey();
        if (n.endsWith("shulker_box")) {
            return ShulkerBox.class;
        }
        return switch (n) {
            case "chest", "trapped_chest" -> Chest.class;
            case "barrel" -> Barrel.class;
            case "dispenser" -> Dispenser.class;
            case "dropper" -> Dropper.class;
            case "hopper" -> Hopper.class;
            case "spawner" -> CreatureSpawner.class;
            default -> BlockState.class;
        };
    }

    // Slots of a container block, minus one for other blocks.
    private int slots() {
        String kind = region.blocks().tileKind(state);
        if (kind == null) {
            return -1;
        }
        return switch (kind) {
            case "minecraft:chest", "minecraft:trapped_chest", "minecraft:barrel", "minecraft:shulker_box" -> 27;
            case "minecraft:dispenser", "minecraft:dropper", "minecraft:crafter" -> 9;
            case "minecraft:hopper", "minecraft:brewing_stand" -> 5;
            case "minecraft:furnace", "minecraft:smoker", "minecraft:blast_furnace" -> 3;
            default -> -1;
        };
    }

    private Inventory inventory() {
        Inventory known = inventory;
        if (known != null) {
            return known;
        }
        int size = slots();
        if (size < 0) {
            throw new UnsupportedOperationException(region.blocks().material(state) + " has no inventory");
        }
        InventoryHolder holder = proxy instanceof InventoryHolder h ? h : null;
        Inventory inv = switch (size) {
            case 9 -> Bukkit.createInventory(holder, InventoryType.DISPENSER);
            case 5 -> Bukkit.createInventory(holder, InventoryType.HOPPER);
            case 3 -> Bukkit.createInventory(holder, InventoryType.FURNACE);
            default -> Bukkit.createInventory(holder, size);
        };
        RegionStore.Tile t = tile;
        if (t != null && t.items != null) {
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

    private @Nullable LootTable lootTable() {
        Object key = data().get("LootTable");
        NamespacedKey k = key instanceof String s ? NamespacedKey.fromString(s) : null;
        return k == null ? null : Bukkit.getLootTable(k);
    }

    private void lootTable(@Nullable LootTable table, @Nullable Long seed) {
        Map<String, Object> d = data();
        if (table == null) {
            d.remove("LootTable");
            d.remove("LootTableSeed");
            return;
        }
        d.put("LootTable", table.getKey().toString());
        if (seed != null && seed != 0) {
            d.put("LootTableSeed", seed);
        } else {
            d.remove("LootTableSeed");
        }
    }

    private @Nullable EntityType spawned() {
        if (data().get("SpawnData") instanceof Map<?, ?> spawn && spawn.get("entity") instanceof Map<?, ?> e
                && e.get("id") instanceof String id) {
            NamespacedKey k = NamespacedKey.fromString(id);
            return k == null ? null : GenEntity.typeOf(k);
        }
        return null;
    }

    private void spawned(@Nullable EntityType type) {
        Map<String, Object> d = data();
        d.remove("SpawnPotentials");
        if (type == null) {
            d.remove("SpawnData");
            return;
        }
        Map<String, Object> entity = Nbt.compound();
        entity.put("id", type.getKey().toString());
        Map<String, Object> spawn = Nbt.compound();
        spawn.put("entity", entity);
        d.put("SpawnData", spawn);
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
                RegionStore.Tile copy = t == null ? null : new RegionStore.Tile(t.kind,
                        Nbt.decodeCompound(Nbt.encode(t.data)),
                        t.items == null ? null : t.items.clone());
                return of(region, x, y, z, state, copy);
            }
            case "getInventory", "getSnapshotInventory", "getBlockInventory" -> {
                return inventory();
            }
            case "getHolder" -> {
                return self;
            }
            case "setLootTable" -> {
                lootTable((LootTable) a[0], a.length > 1 ? (Long) a[1] : null);
                return null;
            }
            case "getLootTable" -> {
                return lootTable();
            }
            case "hasLootTable" -> {
                return data().get("LootTable") != null;
            }
            case "clearLootTable" -> {
                lootTable(null, null);
                return null;
            }
            case "getSeed" -> {
                return data().get("LootTableSeed") instanceof Number s ? s.longValue() : 0L;
            }
            case "setSeed" -> {
                if ((Long) a[0] == 0) {
                    data().remove("LootTableSeed");
                } else {
                    data().put("LootTableSeed", (Long) a[0]);
                }
                return null;
            }
            case "getSpawnedType" -> {
                return spawned();
            }
            case "setSpawnedType" -> {
                spawned((EntityType) a[0]);
                return null;
            }
            case "getDelay" -> {
                return data().get("Delay") instanceof Number d ? d.intValue() : 20;
            }
            case "setDelay" -> {
                data().put("Delay", (short) (int) (Integer) a[0]);
                return null;
            }
            case "isLocked" -> {
                return false;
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
                return new ArrayList<MetadataValue>();
            }
            case "setMetadata", "removeMetadata" -> {
                return null;
            }
            default -> {
                if (method.isDefault()) {
                    return InvocationHandler.invokeDefault(self, method, a);
                }
                throw new UnsupportedOperationException("BlockState." + method.getName()
                        + " is not supported in a limited region");
            }
        }
    }
}

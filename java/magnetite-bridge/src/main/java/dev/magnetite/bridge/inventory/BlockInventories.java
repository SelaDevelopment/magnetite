package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.world.MagnetiteWorld;
import java.util.Arrays;
import java.util.List;
import java.util.function.BiFunction;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.block.data.type.Chest;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryHolder;
import org.jspecify.annotations.Nullable;

/** Inventories of container blocks. */
public final class BlockInventories {

    private BlockInventories() {
    }

    /** Reads and writes one container block through the host call. */
    private record Mirror(int world, int x, int y, int z) implements SlotStore.Mirror {

        @Override
        public MenuPlace place() {
            return MenuPlace.block(world, x, y, z, false);
        }

        @Override
        public byte @Nullable [][] read() {
            return read(SlotStore.Reach.CONTENTS, 0);
        }

        @Override
        public boolean lootable() {
            return true;
        }

        @Override
        public byte @Nullable [][] read(SlotStore.Reach reach, int slot) {
            HostCall.Result r = HostCall.call(HostCall.BLOCK_ITEMS, world,
                    new Wire.Writer().i32(x).i32(y).i32(z).i32(reach.code()).i32(slot).toBytes());
            if (!r.ok()) {
                return null;
            }
            Wire.Reader in = r.reader();
            in.text();
            int count = in.i32();
            byte[][] out = new byte[count][];
            for (int i = 0; i < count; i++) {
                out[i] = in.bytes();
            }
            return out;
        }

        @Override
        public void write(int slot, byte[] item) {
            HostCall.call(HostCall.BLOCK_SLOT_SET, world,
                    new Wire.Writer().i32(x).i32(y).i32(z).i32(slot).bytes(item).toBytes());
        }
    }

    /** The slots of one half of a double chest. */
    private record Half(Mirror all, boolean left) implements SlotStore.Mirror {

        private static final int SIZE = 27;

        @Override
        public MenuPlace place() {
            return MenuPlace.block(all.world(), all.x(), all.y(), all.z(), true);
        }

        private byte @Nullable [][] own(byte @Nullable [][] slots) {
            if (slots == null || slots.length <= SIZE) {
                return slots;
            }
            return left ? Arrays.copyOfRange(slots, SIZE, slots.length) : Arrays.copyOf(slots, SIZE);
        }

        // Counted only while the other half is there.
        private int first() {
            byte[][] slots = left ? all.read() : null;
            return slots != null && slots.length > SIZE ? SIZE : 0;
        }

        @Override
        public byte @Nullable [][] read() {
            return own(all.read());
        }

        @Override
        public boolean lootable() {
            return true;
        }

        @Override
        public byte @Nullable [][] read(SlotStore.Reach reach, int slot) {
            return own(all.read(reach, reach == SlotStore.Reach.SLOT ? slot + first() : slot));
        }

        @Override
        public void write(int slot, byte[] item) {
            all.write(slot + first(), item);
        }
    }

    /** Opens the inventory of one block of a double chest. */
    static Inventory half(Block block, boolean left) {
        int world = block.getWorld() instanceof MagnetiteWorld w ? w.rustId() : 0;
        Mirror all = new Mirror(world, block.getX(), block.getY(), block.getZ());
        return new MagnetiteInventory(block, InventoryType.CHEST, new SlotStore(Half.SIZE, new Half(all, left)));
    }

    /** Opens the inventory of a container block with its state as the holder. */
    public static @Nullable Inventory at(Block block) {
        Inventory plain = block.getWorld() instanceof MagnetiteWorld world
                ? open(world, block.getX(), block.getY(), block.getZ(), (type, slots) -> new MagnetiteInventory(block, type, slots))
                : null;
        return plain == null ? null : TileInventories.typed(plain, null);
    }

    // The two blocks of a double chest in the order of their slots.
    private static Block @Nullable [] blocks(Block block) {
        if (!(block.getBlockData() instanceof Chest chest) || chest.getType() == Chest.Type.SINGLE) {
            return null;
        }
        boolean left = chest.getType() == Chest.Type.LEFT;
        BlockFace side = switch (chest.getFacing()) {
            case NORTH -> BlockFace.EAST;
            case EAST -> BlockFace.SOUTH;
            case SOUTH -> BlockFace.WEST;
            default -> BlockFace.NORTH;
        };
        Block other = block.getRelative(left ? side : side.getOppositeFace());
        return left ? new Block[] {other, block} : new Block[] {block, other};
    }

    /** Returns the positions of the blocks that share the items of a container. */
    static List<int[]> parts(MenuPlace place) {
        Block[] both = MagnetiteWorld.byRustId(place.world()) instanceof MagnetiteWorld w
                ? blocks(w.getBlockAt(place.x(), place.y(), place.z())) : null;
        return both == null ? List.of(new int[] {place.x(), place.y(), place.z()})
                : Arrays.stream(both).map(b -> new int[] {b.getX(), b.getY(), b.getZ()}).toList();
    }

    /** Opens the inventory of one chest block. */
    static Inventory half(int world, int x, int y, int z, boolean left, @Nullable InventoryHolder holder) {
        return new MagnetiteInventory(holder, InventoryType.CHEST,
                new SlotStore(Half.SIZE, new Half(new Mirror(world, x, y, z), left)));
    }

    /** Returns the inventory type of a container block entity. */
    static @Nullable InventoryType typeOf(String kind) {
        return switch (kind.replace("minecraft:", "")) {
            case "chest", "trapped_chest" -> InventoryType.CHEST;
            case "barrel" -> InventoryType.BARREL;
            case "furnace" -> InventoryType.FURNACE;
            case "blast_furnace" -> InventoryType.BLAST_FURNACE;
            case "smoker" -> InventoryType.SMOKER;
            case "hopper" -> InventoryType.HOPPER;
            case "dispenser" -> InventoryType.DISPENSER;
            case "dropper" -> InventoryType.DROPPER;
            case "shulker_box" -> InventoryType.SHULKER_BOX;
            case "brewing_stand" -> InventoryType.BREWING;
            case "crafter" -> InventoryType.CRAFTER;
            case "chiseled_bookshelf" -> InventoryType.CHISELED_BOOKSHELF;
            case "decorated_pot" -> InventoryType.DECORATED_POT;
            case "jukebox" -> InventoryType.JUKEBOX;
            case "lectern" -> InventoryType.LECTERN;
            case "shelf" -> InventoryType.SHELF;
            default -> null;
        };
    }

    /** Opens the inventory of a container block. */
    public static @Nullable Inventory of(MagnetiteWorld world, int x, int y, int z, @Nullable InventoryHolder holder) {
        return open(world, x, y, z, (type, slots) -> new MagnetiteInventory(holder, type, slots));
    }

    private static @Nullable Inventory open(MagnetiteWorld world, int x, int y, int z,
            BiFunction<InventoryType, SlotStore, Inventory> maker) {
        if (!HostCall.available()) {
            return null;
        }
        HostCall.Result r = HostCall.call(HostCall.BLOCK_ITEMS, world.rustId(),
                new Wire.Writer().i32(x).i32(y).i32(z).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        String kind = in.text();
        int size = in.i32();
        InventoryType type = typeOf(kind);
        SlotStore slots = new SlotStore(size, new Mirror(world.rustId(), x, y, z));
        Block[] chest = type == InventoryType.CHEST && size == 2 * Half.SIZE ? blocks(world.getBlockAt(x, y, z)) : null;
        return chest == null ? maker.apply(type == null ? InventoryType.CHEST : type, slots)
                : new DoubleChestSlots(slots, chest[0], chest[1]);
    }
}

package dev.magnetite.extractor;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.mojang.serialization.Dynamic;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.NbtOps;
import net.minecraft.nbt.Tag;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.util.datafix.fixes.BlockStateData;
import net.minecraft.util.datafix.fixes.ItemIdFix;
import net.minecraft.util.datafix.fixes.References;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;
import net.minecraft.world.phys.shapes.CollisionContext;
import net.minecraft.world.phys.shapes.VoxelShape;

/** Dumps the upgraded legacy block and item tables and the shapes of every block state. */
public final class LegacyShapesExtractor {
    // Item names by number from 409 on.
    private static final int NEWER_FROM = 409;
    private static final List<String> NEWER = List.of("prismarine_shard", "prismarine_crystals", "rabbit",
            "cooked_rabbit", "rabbit_stew", "rabbit_foot", "rabbit_hide", "armor_stand", "iron_horse_armor",
            "golden_horse_armor", "diamond_horse_armor", "lead", "name_tag", "command_block_minecart", "mutton",
            "cooked_mutton", "banner", "end_crystal", "spruce_door", "birch_door", "jungle_door", "acacia_door",
            "dark_oak_door", "chorus_fruit", "chorus_fruit_popped", "beetroot", "beetroot_seeds", "beetroot_soup",
            "dragon_breath", "splash_potion", "spectral_arrow", "tipped_arrow", "lingering_potion", "shield", "elytra",
            "spruce_boat", "birch_boat", "jungle_boat", "acacia_boat", "dark_oak_boat", "totem_of_undying",
            "shulker_shell", "", "iron_nugget", "knowledge_book");

    private LegacyShapesExtractor() {}

    /** Entry point for a run of only these tables. */
    public static void main(String[] args) throws Exception {
        Path out = Path.of(args[0]);
        Files.createDirectories(out);
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        write(out);
        System.out.println("[magnetite] legacy and shape tables done");
    }

    /** Writes both tables. */
    public static void write(Path out) throws Exception {
        writeLegacy(out);
        writeShapes(out);
    }

    private static int version() {
        return SharedConstants.getCurrentVersion().dataVersion().version();
    }

    /** Every legacy block and item id and data value as its upgraded state or item. */
    private static void writeLegacy(Path out) throws Exception {
        int now = version();
        JsonArray blocks = new JsonArray();
        for (int key = 0; key < 4096; key++) {
            Dynamic<?> tag = BlockStateData.getTag(key);
            Dynamic<?> upgraded = DataFixers.getDataFixer().update(References.BLOCK_STATE, tag, 100, now);
            // Newer versions name the fields id and properties.
            String name = upgraded.get("id").asString(upgraded.get("Name").asString(""));
            if (name.isEmpty() || name.contains("%%FILTER_ME%%")) {
                continue;
            }
            JsonArray entry = new JsonArray();
            entry.add(key);
            entry.add(name);
            JsonObject props = new JsonObject();
            Dynamic<?> properties = upgraded.get("properties").result().isPresent() ? upgraded.get("properties").orElseEmptyMap()
                    : upgraded.get("Properties").orElseEmptyMap();
            properties.asMapOpt().result().ifPresent(m -> m.forEach(p -> props.addProperty(
                    p.getFirst().asString(""), p.getSecond().asString(""))));
            entry.add(props);
            blocks.add(entry);
        }
        JsonArray items = new JsonArray();
        for (int id = 0; id < 2268; id++) {
            String name = oldName(id);
            if (name == null || name.equals("minecraft:air") && id != 0) {
                continue;
            }
            for (int data = 0; data < 16; data++) {
                CompoundTag stack = new CompoundTag();
                stack.putString("id", name);
                stack.putByte("Count", (byte) 1);
                stack.putShort("Damage", (short) data);
                Dynamic<Tag> upgraded = DataFixers.getDataFixer().update(References.ITEM_STACK,
                        new Dynamic<>(NbtOps.INSTANCE, stack), 100, now);
                String item = upgraded.get("id").asString("");
                if (item.isEmpty()) {
                    continue;
                }
                JsonArray entry = new JsonArray();
                entry.add(id);
                entry.add(data);
                entry.add(item);
                items.add(entry);
            }
        }
        JsonObject root = new JsonObject();
        root.add("blocks", blocks);
        root.add("items", items);
        Json.write(out.resolve("legacy_blocks.json"), root);
    }

    private static String oldName(int id) {
        int newer = id - NEWER_FROM;
        if (newer < 0 || newer >= NEWER.size()) {
            return ItemIdFix.getItem(id);
        }
        return NEWER.get(newer).isEmpty() ? null : "minecraft:" + NEWER.get(newer);
    }

    /** Outline and visual shapes per state without offset. */
    private static void writeShapes(Path out) throws Exception {
        Method horizontal = BlockBehaviour.class
                .getDeclaredMethod("getMaxHorizontalOffset");
        Method vertical = BlockBehaviour.class
                .getDeclaredMethod("getMaxVerticalOffset");
        horizontal.setAccessible(true);
        vertical.setAccessible(true);
        Map<String, Integer> index = new HashMap<>();
        List<JsonArray> shapes = new ArrayList<>();
        JsonArray states = new JsonArray();
        BlockPos zero = BlockPos.ZERO;
        // A second spot whose offset differs from the one at zero.
        BlockPos other = new BlockPos(1, 0, 3);
        for (int id = 0; id < Block.BLOCK_STATE_REGISTRY.size(); id++) {
            BlockState state = Block.BLOCK_STATE_REGISTRY.byId(id);
            Vec3 at0 = state.getOffset(zero);
            Vec3 at1 = state.getOffset(other);
            int kind = 0;
            if (state.hasOffsetFunction()) {
                kind = at0.y != 0 || at1.y != 0 ? 2 : 1;
            }
            VoxelShape outline0 = state.getShape(EmptyBlockGetter.INSTANCE, zero);
            VoxelShape outline1 = state.getShape(EmptyBlockGetter.INSTANCE, other);
            VoxelShape visual0 = state.getVisualShape(EmptyBlockGetter.INSTANCE, zero, CollisionContext.empty());
            VoxelShape visual1 = state.getVisualShape(EmptyBlockGetter.INSTANCE, other, CollisionContext.empty());
            boolean outlineMoves = kind != 0 && moves(outline0, outline1, at0, at1);
            boolean visualMoves = kind != 0 && moves(visual0, visual1, at0, at1);
            JsonArray entry = new JsonArray();
            entry.add(intern(outlineMoves ? outline0.move(at0.reverse()) : outline0, index, shapes));
            entry.add(intern(visualMoves ? visual0.move(at0.reverse()) : visual0, index, shapes));
            entry.add(kind | (outlineMoves ? 4 : 0) | (visualMoves ? 8 : 0));
            Block block = state.getBlock();
            entry.add(kind == 0 ? 0.0f : (float) horizontal.invoke(block));
            entry.add(kind == 2 ? (float) vertical.invoke(block) : 0.0f);
            states.add(entry);
        }
        JsonArray all = new JsonArray();
        shapes.forEach(all::add);
        JsonObject root = new JsonObject();
        root.add("shapes", all);
        root.add("states", states);
        Json.write(out.resolve("block_shapes.json"), root);
    }

    // True when the shape at the second spot is the one at zero moved by the change of offset.
    private static boolean moves(VoxelShape a, VoxelShape b, Vec3 at0, Vec3 at1) {
        if (at0.equals(at1)) {
            return false;
        }
        return boxes(a.move(at1.subtract(at0))).toString().equals(boxes(b).toString());
    }

    private static JsonArray boxes(VoxelShape shape) {
        JsonArray boxes = new JsonArray();
        for (AABB box : shape.toAabbs()) {
            JsonArray a = new JsonArray();
            a.add(round(box.minX));
            a.add(round(box.minY));
            a.add(round(box.minZ));
            a.add(round(box.maxX));
            a.add(round(box.maxY));
            a.add(round(box.maxZ));
            boxes.add(a);
        }
        return boxes;
    }

    // Rounds away float noise from moving a shape back and forth.
    private static double round(double v) {
        return Math.round(v * 1.0e9) / 1.0e9;
    }

    private static int intern(VoxelShape shape, Map<String, Integer> index, List<JsonArray> shapes) {
        JsonArray boxes = boxes(shape);
        String key = boxes.toString();
        Integer i = index.get(key);
        if (i == null) {
            i = shapes.size();
            index.put(key, i);
            shapes.add(boxes);
        }
        return i;
    }
}

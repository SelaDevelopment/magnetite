package dev.magnetite.extractor;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.mojang.serialization.JsonOps;
import java.lang.reflect.Field;
import java.nio.file.Path;
import net.minecraft.core.Direction;
import net.minecraft.core.component.TypedDataComponent;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.RegistryOps;
import net.minecraft.util.valueproviders.ConstantInt;
import net.minecraft.util.valueproviders.IntProvider;
import net.minecraft.util.valueproviders.UniformInt;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.StandingAndWallBlockItem;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.DropExperienceBlock;
import net.minecraft.world.level.block.RedStoneOreBlock;
import net.minecraft.world.level.block.SculkCatalystBlock;
import net.minecraft.world.level.block.SculkSensorBlock;
import net.minecraft.world.level.block.SculkShriekerBlock;

/** Dumps the default data components of every item with the vanilla codecs. */
public final class ItemComponentsExtractor {
    private ItemComponentsExtractor() {}

    /** Writes item_components.json. */
    public static void write(VanillaContext ctx, Path out) throws Exception {
        RegistryOps<JsonElement> ops = ctx.registries().compositeAccess().createSerializationContext(JsonOps.INSTANCE);
        JsonObject root = new JsonObject();
        for (Item item : BuiltInRegistries.ITEM) {
            JsonObject comps = new JsonObject();
            for (TypedDataComponent<?> c : item.components()) {
                var key = BuiltInRegistries.DATA_COMPONENT_TYPE.getKey(c.type());
                if (key == null) {
                    continue;
                }
                try {
                    c.encodeValue(ops).result().ifPresent(v -> comps.add(key.toString(), v));
                } catch (RuntimeException e) {
                    // Components without a persistent codec are skipped.
                }
            }
            root.add(BuiltInRegistries.ITEM.getKey(item).toString(), comps);
        }
        Json.write(out.resolve("item_components.json"), root);
        writeInfo(out);
        writeBlockXp(out);
    }

    // Experience ranges of blocks that drop experience when mined.
    private static void writeBlockXp(Path out) throws Exception {
        JsonObject root = new JsonObject();
        Field range = DropExperienceBlock.class.getDeclaredField("xpRange");
        range.setAccessible(true);
        Field catalyst = SculkCatalystBlock.class.getDeclaredField("xpRange");
        catalyst.setAccessible(true);
        for (var block : BuiltInRegistries.BLOCK) {
            IntProvider p = null;
            if (block instanceof DropExperienceBlock) {
                p = (IntProvider) range.get(block);
            } else if (block instanceof SculkCatalystBlock) {
                p = (IntProvider) catalyst.get(block);
            } else if (block instanceof RedStoneOreBlock) {
                p = UniformInt.of(1, 5);
            } else if (block instanceof SculkSensorBlock
                    || block instanceof SculkShriekerBlock) {
                p = ConstantInt.of(5);
            }
            if (p != null) {
                JsonObject o = new JsonObject();
                o.addProperty("min", p.minInclusive());
                o.addProperty("max", p.maxInclusive());
                root.add(BuiltInRegistries.BLOCK.getKey(block).toString(), o);
            }
        }
        Json.write(out.resolve("block_xp.json"), root);
    }

    // Item class names and the blocks block items place.
    private static void writeInfo(Path out) throws Exception {
        JsonObject root = new JsonObject();
        for (Item item : BuiltInRegistries.ITEM) {
            JsonObject o = new JsonObject();
            o.addProperty("class", item.getClass().getSimpleName());
            JsonArray supers = new JsonArray();
            for (Class<?> c = item.getClass().getSuperclass(); c != null && c != Object.class; c = c.getSuperclass()) {
                supers.add(c.getSimpleName());
            }
            o.add("supers", supers);
            if (item instanceof BlockItem bi) {
                o.addProperty("block", BuiltInRegistries.BLOCK.getKey(bi.getBlock()).toString());
            }
            if (item instanceof StandingAndWallBlockItem) {
                Field wall = StandingAndWallBlockItem.class.getDeclaredField("wallBlock");
                wall.setAccessible(true);
                o.addProperty("wall_block", BuiltInRegistries.BLOCK.getKey((Block) wall.get(item)).toString());
                Field dir = StandingAndWallBlockItem.class.getDeclaredField("attachmentDirection");
                dir.setAccessible(true);
                o.addProperty("attachment", ((Direction) dir.get(item)).getName());
            }
            root.add(BuiltInRegistries.ITEM.getKey(item).toString(), o);
        }
        Json.write(out.resolve("item_info.json"), root);
    }
}

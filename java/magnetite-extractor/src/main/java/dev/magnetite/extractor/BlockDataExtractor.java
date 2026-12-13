package dev.magnetite.extractor;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.nio.file.Path;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.SoundType;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockState;

/** Dumps class names, hardness, sounds, items, block entities and per state flags per block. */
public final class BlockDataExtractor {
    private BlockDataExtractor() {}

    /** Writes the block data table. */
    public static void write(Path out) throws Exception {
        JsonObject blocks = new JsonObject();
        for (Block block : BuiltInRegistries.BLOCK) {
            JsonObject b = new JsonObject();
            b.addProperty("class", block.getClass().getSimpleName());
            JsonArray supers = new JsonArray();
            for (Class<?> c = block.getClass().getSuperclass(); c != null && c != Object.class; c = c.getSuperclass()) {
                supers.add(c.getSimpleName());
            }
            b.add("supers", supers);
            BlockState def = block.defaultBlockState();
            b.addProperty("destroy_time", def.getDestroySpeed(EmptyBlockGetter.INSTANCE, BlockPos.ZERO));
            b.addProperty("explosion_resistance", block.getExplosionResistance());
            b.addProperty("requires_tool", def.requiresCorrectToolForDrops());
            SoundType sound = def.getSoundType();
            JsonObject s = new JsonObject();
            s.addProperty("volume", sound.getVolume());
            s.addProperty("pitch", sound.getPitch());
            s.addProperty("break", name(sound.getBreakSound()));
            s.addProperty("step", name(sound.getStepSound()));
            s.addProperty("place", name(sound.getPlaceSound()));
            s.addProperty("hit", name(sound.getHitSound()));
            s.addProperty("fall", name(sound.getFallSound()));
            b.add("sound", s);
            Item item = block.asItem();
            b.addProperty("item", item == Items.AIR ? null : BuiltInRegistries.ITEM.getKey(item).toString());
            String be = null;
            for (BlockEntityType<?> type : BuiltInRegistries.BLOCK_ENTITY_TYPE) {
                if (type.isValid(def)) {
                    be = BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(type).toString();
                    break;
                }
            }
            b.addProperty("block_entity", be);
            blocks.add(BuiltInRegistries.BLOCK.getKey(block).toString(), b);
        }
        int count = 0;
        for (BlockState ignored : Block.BLOCK_STATE_REGISTRY) {
            count++;
        }
        // Bit 0 randomly ticking, bit 1 redstone conductor.
        JsonArray states = new JsonArray();
        for (int id = 0; id < count; id++) {
            BlockState state = Block.BLOCK_STATE_REGISTRY.byId(id);
            int flags = 0;
            if (state.isRandomlyTicking()) {
                flags |= 1;
            }
            try {
                if (state.isRedstoneConductor(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)) {
                    flags |= 2;
                }
            } catch (RuntimeException e) {
                // A predicate that needs a real level counts as not conducting.
            }
            states.add(flags);
        }
        JsonObject root = new JsonObject();
        root.add("blocks", blocks);
        root.add("states", states);
        Json.write(out.resolve("block_data.json"), root);
    }

    private static String name(SoundEvent e) {
        return e.location().toString();
    }
}

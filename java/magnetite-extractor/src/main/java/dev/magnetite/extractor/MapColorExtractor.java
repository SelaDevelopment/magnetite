package dev.magnetite.extractor;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.nio.file.Path;
import net.minecraft.core.BlockPos;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.material.MapColor;

/** Dumps the map color palette and the map color id of every block state. */
public final class MapColorExtractor {
    private MapColorExtractor() {}

    /** Writes map_colors.json. */
    public static void write(Path out) throws Exception {
        JsonArray palette = new JsonArray();
        for (int i = 0; i < 64; i++) {
            palette.add(MapColor.byId(i).col);
        }
        int count = 0;
        for (BlockState ignored : Block.BLOCK_STATE_REGISTRY) {
            count++;
        }
        JsonArray states = new JsonArray();
        for (int id = 0; id < count; id++) {
            BlockState state = Block.BLOCK_STATE_REGISTRY.byId(id);
            int color = 0;
            try {
                color = state.getMapColor(EmptyBlockGetter.INSTANCE, BlockPos.ZERO).id;
            } catch (RuntimeException e) {
                // A block that needs a real level has no map color here.
            }
            states.add(color);
        }
        JsonObject o = new JsonObject();
        o.add("palette", palette);
        o.add("states", states);
        Json.write(out.resolve("map_colors.json"), o);
    }
}

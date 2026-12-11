package dev.magnetite.extractor;

import com.google.gson.JsonObject;
import java.nio.file.Path;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;

/** Dumps the note block instrument and the piston push reaction of every block. */
public final class RedstoneExtractor {
    private RedstoneExtractor() {}

    /** Writes the redstone data table. */
    public static void write(Path out) throws Exception {
        JsonObject blocks = new JsonObject();
        for (Block block : BuiltInRegistries.BLOCK) {
            BlockState state = block.defaultBlockState();
            JsonObject b = new JsonObject();
            b.addProperty("instrument", state.instrument().getSerializedName());
            b.addProperty("push", state.getPistonPushReaction().name());
            blocks.add(BuiltInRegistries.BLOCK.getKey(block).toString(), b);
        }
        Json.write(out.resolve("redstone_data.json"), blocks);
    }
}

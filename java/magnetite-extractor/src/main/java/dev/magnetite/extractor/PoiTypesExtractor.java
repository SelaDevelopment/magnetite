package dev.magnetite.extractor;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.TreeMap;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.entity.ai.village.poi.PoiType;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;

/** Dumps the point of interest types with their block states, tickets and ranges. */
public final class PoiTypesExtractor {
    private PoiTypesExtractor() {}

    /** Writes poi_types.json. */
    public static void write(Path out) throws Exception {
        JsonObject root = new JsonObject();
        TreeMap<String, JsonObject> sorted = new TreeMap<>();
        BuiltInRegistries.POINT_OF_INTEREST_TYPE.entrySet().forEach(e -> {
            PoiType type = e.getValue();
            JsonObject o = new JsonObject();
            o.addProperty("max_tickets", type.maxTickets());
            o.addProperty("valid_range", type.validRange());
            List<Integer> ids = new ArrayList<>();
            for (BlockState state : type.matchingStates()) {
                ids.add(Block.BLOCK_STATE_REGISTRY.getId(state));
            }
            ids.sort(Integer::compare);
            JsonArray states = new JsonArray();
            ids.forEach(states::add);
            o.add("states", states);
            sorted.put(e.getKey().identifier().toString(), o);
        });
        sorted.forEach(root::add);
        Json.write(out.resolve("poi_types.json"), root);
    }
}

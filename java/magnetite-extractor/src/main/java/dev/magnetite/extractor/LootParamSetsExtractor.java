package dev.magnetite.extractor;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.nio.file.Path;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.util.context.ContextKey;
import net.minecraft.world.level.storage.loot.LootTable;
import net.minecraft.world.level.storage.loot.parameters.LootContextParamSets;

/** Dumps the loot context parameter sets with their required and allowed keys. */
public final class LootParamSetsExtractor {
    private LootParamSetsExtractor() {}

    /** Writes loot_param_sets.json. */
    public static void write(Path out) throws Exception {
        TreeMap<String, JsonObject> sorted = new TreeMap<>();
        BuiltInRegistries.CONTEXT_KEY_SET.entrySet().forEach(e -> {
            JsonObject o = new JsonObject();
            o.add("required", names(e.getValue().required()));
            o.add("allowed", names(e.getValue().allowed()));
            sorted.put(e.getKey().identifier().toString(), o);
        });
        JsonObject sets = new JsonObject();
        sorted.forEach(sets::add);
        JsonObject root = new JsonObject();
        root.addProperty("default", BuiltInRegistries.CONTEXT_KEY_SET.getKey(LootTable.DEFAULT_PARAM_SET).toString());
        root.addProperty("empty", BuiltInRegistries.CONTEXT_KEY_SET.getKey(LootContextParamSets.EMPTY).toString());
        root.add("sets", sets);
        Json.write(out.resolve("loot_param_sets.json"), root);
    }

    private static JsonArray names(Set<ContextKey<?>> keys) {
        TreeSet<String> sorted = new TreeSet<>();
        keys.forEach(k -> sorted.add(k.name().toString()));
        JsonArray list = new JsonArray();
        sorted.forEach(list::add);
        return list;
    }
}

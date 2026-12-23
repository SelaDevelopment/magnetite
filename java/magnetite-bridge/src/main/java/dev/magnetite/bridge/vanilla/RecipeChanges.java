package dev.magnetite.bridge.vanilla;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.google.gson.JsonPrimitive;
import com.mojang.serialization.DynamicOps;
import com.mojang.serialization.JsonOps;
import com.mojang.serialization.Lifecycle;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.server.ServerRecipes;
import java.util.HexFormat;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Optional;
import java.util.logging.Logger;
import java.util.stream.Stream;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.MappedRegistry;
import net.minecraft.core.RegistrationInfo;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.item.ItemStackTemplate;
import net.minecraft.world.item.crafting.Recipe;
import net.minecraft.world.item.crafting.RecipeHolder;
import net.minecraft.world.item.crafting.RecipeManager;
import org.bukkit.craftbukkit.inventory.CraftItemStack;
import org.bukkit.inventory.ItemStack;

/** Puts the recipes that data packs and plugins changed over the ones of Mojang's jar. */
final class RecipeChanges {

    private static final Logger LOGGER = Logger.getLogger("Magnetite");

    private RecipeChanges() {
    }

    /** Returns the recipes after the changes. */
    static RecipeManager over(RecipeManager game, HolderLookup.Provider registries, ServerRecipes.Changes changes) {
        Map<ResourceKey<Recipe<?>>, Recipe<?>> all = new LinkedHashMap<>();
        if (!changes.cleared()) {
            for (RecipeHolder<?> holder : game.getRecipes()) {
                all.put(holder.id(), holder.value());
            }
        }
        DynamicOps<JsonElement> ops = registries.createSerializationContext(JsonOps.INSTANCE);
        for (ServerRecipes.Change change : changes.recipes()) {
            ResourceKey<Recipe<?>> key = key(change.id());
            String json = change.json();
            all.remove(key);
            if (json != null) {
                read(JsonParser.parseString(json), ops).ifPresent(recipe -> all.put(key, recipe));
            }
        }
        MappedRegistry<Recipe<?>> registry = new MappedRegistry<>(Registries.RECIPE, Lifecycle.stable());
        all.forEach((key, recipe) -> registry.register(key, recipe, RegistrationInfo.BUILT_IN));
        registry.freeze();
        RecipeManager made = new RecipeManager(HolderLookup.Provider.create(Stream.of(registry)));
        made.finalizeRecipeLoading(FeatureFlags.DEFAULT_FLAGS);
        return made;
    }

    private static Optional<Recipe<?>> read(JsonElement json, DynamicOps<JsonElement> ops) {
        return Recipe.DIRECT_CODEC.parse(ops, plain(json, ops))
                .resultOrPartial(why -> LOGGER.fine("Minecraft cannot read a recipe: " + why));
    }

    private static ResourceKey<Recipe<?>> key(String id) {
        return ResourceKey.create(Registries.RECIPE, Identifier.parse(id));
    }

    private static ItemStack stack(JsonElement hex) {
        ItemStack found = ItemCodec.decode(HexFormat.of().parseHex(hex.getAsString()));
        return found == null ? ItemStack.empty() : found;
    }

    // Writes the stacks a plugin gave the way Minecraft does.
    private static JsonElement plain(JsonElement from, DynamicOps<JsonElement> ops) {
        if (from instanceof JsonArray list) {
            JsonArray out = new JsonArray();
            list.forEach(value -> out.add(plain(value, ops)));
            return out;
        }
        if (!(from instanceof JsonObject object)) {
            return from;
        }
        if (object.get(ServerRecipes.ITEM) instanceof JsonPrimitive hex) {
            ItemStack item = stack(hex);
            return item.isEmpty() ? object : ItemStackTemplate.CODEC.encodeStart(ops,
                    ItemStackTemplate.fromStack(CraftItemStack.asNMSCopy(item))).result().orElse(object);
        }
        if (object.get(ServerRecipes.EXACT) instanceof JsonArray exact) {
            JsonArray out = new JsonArray();
            exact.forEach(hex -> out.add(stack(hex).getType().getKey().toString()));
            return out;
        }
        JsonObject out = new JsonObject();
        object.entrySet().forEach(entry -> out.add(entry.getKey(), plain(entry.getValue(), ops)));
        return out;
    }
}

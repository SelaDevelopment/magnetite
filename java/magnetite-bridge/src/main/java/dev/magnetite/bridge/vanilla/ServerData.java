package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.server.ServerRecipes;
import java.util.List;
import net.minecraft.commands.Commands;
import net.minecraft.core.LayeredRegistryAccess;
import net.minecraft.core.RegistryAccess;
import net.minecraft.server.RegistryLayer;
import net.minecraft.server.ReloadableServerResources;
import net.minecraft.server.permissions.LevelBasedPermissionSet;
import net.minecraft.server.packs.resources.ResourceManager;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.item.crafting.RecipeManager;
import org.jspecify.annotations.Nullable;

/** The recipes and loot tables and advancements of Mojang's jar. They load when a plugin asks for them. */
public final class ServerData {

    private @Nullable LayeredRegistryAccess<RegistryLayer> layers;
    private @Nullable ReloadableServerResources loaded;
    private @Nullable RecipeManager recipes;
    private long generation;

    /** Returns the data of Mojang's jar. */
    public static ResourceManager resources() {
        return LazyRegistries.resources();
    }

    /** Returns every registry of the server by layer. */
    public synchronized LayeredRegistryAccess<RegistryLayer> layers() {
        LayeredRegistryAccess<RegistryLayer> known = layers;
        if (known == null) {
            RegistryAccess.Frozen all = VanillaRuntime.protocols().access instanceof LazyRegistries lazy ? lazy.all()
                    : VanillaRuntime.registries();
            known = new LayeredRegistryAccess<>(List.of(RegistryLayer.values())).replaceFrom(RegistryLayer.STATIC, all);
            layers = known;
        }
        return known;
    }

    /** Returns the loaded data. */
    public synchronized ReloadableServerResources loaded() {
        ReloadableServerResources known = loaded;
        if (known == null) {
            known = ReloadableServerResources.loadResources(resources(), layers(), List.of(),
                    FeatureFlags.DEFAULT_FLAGS, Commands.CommandSelection.DEDICATED,
                    LevelBasedPermissionSet.GAMEMASTER, Runnable::run, Runnable::run).join();
            known.getRecipeManager().finalizeRecipeLoading(FeatureFlags.DEFAULT_FLAGS);
            loaded = known;
        }
        return known;
    }

    /** Returns the recipes with what data packs and plugins changed. */
    public synchronized RecipeManager recipes() {
        RecipeManager game = loaded().getRecipeManager();
        ServerRecipes.Changes changes = ServerRecipes.changes(generation);
        if (changes != null) {
            generation = changes.generation();
            recipes = changes.cleared() || !changes.recipes().isEmpty()
                    ? RecipeChanges.over(game, layers().compositeAccess(), changes) : null;
        }
        return recipes == null ? game : recipes;
    }
}

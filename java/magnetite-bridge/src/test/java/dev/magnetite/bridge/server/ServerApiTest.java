package dev.magnetite.bridge.server;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.destroystokyo.paper.entity.ai.GoalType;
import com.destroystokyo.paper.entity.ai.VanillaGoal;
import com.google.gson.JsonObject;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.inventory.MagnetiteItemStack;
import java.util.EnumSet;
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.inventory.BrewingRecipe;
import org.bukkit.inventory.RecipeChoice;
import org.bukkit.potion.PotionType;
import org.junit.jupiter.api.Test;

/** Mob goals. */
class ServerApiTest {

    @Test
    void goalTypesMapToTheSelectorFlags() {
        assertEquals(3, MagnetiteMobGoals.flagsOf(EnumSet.of(GoalType.MOVE, GoalType.LOOK)));
        assertEquals(8, MagnetiteMobGoals.flagsOf(EnumSet.of(GoalType.TARGET)));
        assertEquals(16, MagnetiteMobGoals.flagsOf(EnumSet.of(GoalType.UNKNOWN_BEHAVIOR)));
        assertEquals(EnumSet.allOf(GoalType.class), MagnetiteMobGoals.typesOf(31));
        assertEquals(EnumSet.of(GoalType.JUMP), MagnetiteMobGoals.typesOf(4));
        assertTrue(MagnetiteMobGoals.typesOf(0).isEmpty());
    }

    @Test
    void publishedBuildsShowTheirNumber() {
        PlainTextComponentSerializer plain = PlainTextComponentSerializer.plainText();
        assertEquals("Newest.", plain.serialize(BuiltInCommands.Fetcher.status(2, "Newest.", "https://page")));
        assertEquals("Behind.\nDownload it at https://page",
                plain.serialize(BuiltInCommands.Fetcher.status(3, "Behind.", "https://page")));
        assertEquals("build.12", MagnetiteBuildInfo.serverVersion(12));
        assertEquals(MagnetiteBuildInfo.bridgeVersion(), MagnetiteBuildInfo.serverVersion(0));
    }

    @Test
    void vanillaGoalsHandOutThePaperKeys() {
        assertSame(VanillaGoal.FLOAT, MagnetiteMobGoals.vanillaKeys().get("float"));
        assertSame(VanillaGoal.ZOMBIE_ATTACK, MagnetiteMobGoals.vanillaKeys().get("zombie_attack"));
        assertSame(VanillaGoal.NEAREST_ATTACKABLE, MagnetiteMobGoals.vanillaKeys().get("nearest_attackable"));
    }

    @Test
    void brewingRecipesTravelAsVanillaBrewingJson() {
        NamespacedKey key = new NamespacedKey("magnetite_test", "brew");
        BrewingRecipe recipe = new BrewingRecipe(key, new MagnetiteItemStack(Material.DIAMOND, 2),
                new RecipeChoice.MaterialChoice(Material.POTION), new RecipeChoice.MaterialChoice(Material.EMERALD));
        JsonObject json = ServerRecipes.toJson(recipe);
        assertEquals("minecraft:brewing", json.get("type").getAsString());
        assertEquals("minecraft:potion", json.getAsJsonObject("input").get("item").getAsString());
        assertEquals("minecraft:emerald", json.getAsJsonObject("reagent").get("item").getAsString());
        assertEquals(2, json.getAsJsonObject("output").get("count").getAsInt());
        // Rust describes brewing as kind eight.
        Wire.Writer w = new Wire.Writer().i32(8).bytes(new byte[0]).text("").text("").i32(0).i32(0);
        assertTrue(ServerRecipes.read(key, new Wire.Reader(w.toBytes())) instanceof BrewingRecipe);
    }

    @Test
    @SuppressWarnings({"deprecation", "removal"})
    void potionEffectsTakeTheBaseType() {
        MagnetitePotionBrewer brewer = new MagnetitePotionBrewer();
        assertThrows(IllegalArgumentException.class, () -> brewer.getEffects(PotionType.STRONG_HEALING, false, false));
        assertThrows(IllegalArgumentException.class, () -> brewer.getEffects(PotionType.LONG_SWIFTNESS, false, false));
    }

    @Test
    void dataPacksNeedTheServer() {
        MagnetiteDatapackManager packs = new MagnetiteDatapackManager();
        assertThrows(IllegalStateException.class, packs::getPacks);
    }
}

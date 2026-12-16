package dev.magnetite.bridge.inventory;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

import java.util.Map;
import net.kyori.adventure.text.Component;
import org.junit.jupiter.api.Test;

/** Names that depend on the components of an item. */
class ItemNamesTest {

    private static Component name(String item, Object value, String component) {
        return ItemNames.of(item, "key", Map.of("minecraft:" + component, value));
    }

    @Test
    void potionsAreNamedAfterTheirEffect() {
        assertEquals(Component.translatable("key.effect.empty"), name("potion", Map.of(), "potion_contents"));
        assertEquals(Component.translatable("key.effect.swiftness"),
                name("tipped_arrow", Map.of("potion", "minecraft:long_swiftness"), "potion_contents"));
        assertEquals(Component.translatable("key.effect.healing"),
                name("splash_potion", "minecraft:strong_healing", "potion_contents"));
        assertEquals(Component.translatable("key.effect.own"),
                name("potion", Map.of("custom_name", "own"), "potion_contents"));
    }

    @Test
    void otherItemsFollowTheirComponents() {
        assertEquals(Component.translatable("item.minecraft.lodestone_compass"),
                name("compass", Map.of(), "lodestone_tracker"));
        assertEquals(Component.translatable("key.named", Component.text("Someone")),
                name("player_head", Map.of("name", "Someone"), "profile"));
        assertEquals(Component.translatable("key.red"), name("shield", "red", "base_color"));
        assertNull(name("stone", "red", "base_color"));
        assertNull(name("player_head", Map.of(), "profile"));
    }
}

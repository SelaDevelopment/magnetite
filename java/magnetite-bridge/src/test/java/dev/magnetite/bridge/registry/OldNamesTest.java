package dev.magnetite.bridge.registry;

import static org.junit.jupiter.api.Assertions.assertDoesNotThrow;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;

import java.util.Map;
import org.bukkit.Material;
import org.bukkit.block.Biome;
import org.bukkit.entity.EntityType;
import org.junit.jupiter.api.Test;

/** Checks the older names of constants. */
class OldNamesTest {

    @Test
    void oldNamesAreGoneAndLeadToConstantsThatExist() throws ClassNotFoundException {
        for (String type : OldNames.renamedTypes()) {
            Class<?> owner = Class.forName(type.replace('/', '.'), false, OldNamesTest.class.getClassLoader());
            for (Map.Entry<String, String> name : OldNames.renamed(type).entrySet()) {
                assertThrows(NoSuchFieldException.class, () -> owner.getField(name.getKey()));
                assertDoesNotThrow(() -> owner.getField(name.getValue()));
            }
        }
    }

    @Test
    void namesKeepTheirCaseAndCurrentNamesStay() {
        assertEquals("item", OldNames.of(EntityType.class, "dropped_item"));
        assertEquals("ITEM", OldNames.of(EntityType.class, "DROPPED_ITEM"));
        assertEquals("ZOMBIE", OldNames.of(EntityType.class, "ZOMBIE"));
        assertEquals("nether_wastes", OldNames.of(Biome.class, "nether"));
        assertEquals("STONE", OldNames.of(Material.class, "STONE"));
        assertEquals("MAX_HEALTH", OldNames.constant("org/bukkit/attribute/Attribute", "GENERIC_MAX_HEALTH"));
        assertEquals("UNBREAKING", OldNames.constant("org/bukkit/enchantments/Enchantment", "DURABILITY"));
        assertEquals("UNBREAKING", OldNames.constant("org/bukkit/enchantments/Enchantment", "UNBREAKING"));
    }
}

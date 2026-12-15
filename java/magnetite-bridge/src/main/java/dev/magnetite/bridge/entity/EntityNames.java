// English names of entity types.
package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.server.Text;
import java.util.Map;
import net.kyori.adventure.text.TranslatableComponent;
import org.bukkit.inventory.ItemStack;

/** English names of entity types. */
final class EntityNames {
    private static final String CHEST_BOAT = "_chest_boat";
    private static final String CHEST_RAFT = "_chest_raft";

    // Names that do not follow from the type key.
    private static final Map<String, String> OWN = Map.ofEntries(
            Map.entry("breeze_wind_charge", "Wind Charge"),
            Map.entry("chest_minecart", "Minecart with Chest"),
            Map.entry("command_block_minecart", "Minecart with Command Block"),
            Map.entry("egg", "Thrown Egg"),
            Map.entry("ender_pearl", "Thrown Ender Pearl"),
            Map.entry("experience_bottle", "Thrown Bottle o' Enchanting"),
            Map.entry("eye_of_ender", "Eye of Ender"),
            Map.entry("furnace_minecart", "Minecart with Furnace"),
            Map.entry("hopper_minecart", "Minecart with Hopper"),
            Map.entry("spawner_minecart", "Minecart with Monster Spawner"),
            Map.entry("tnt", "Primed TNT"),
            Map.entry("tnt_minecart", "Minecart with TNT"));

    private EntityNames() {
    }

    /** The name of a type by its key without the namespace. */
    static String of(String key) {
        String own = OWN.get(key);
        if (own != null) {
            return own;
        }
        if (key.endsWith(CHEST_BOAT)) {
            return words(key.substring(0, key.length() - CHEST_BOAT.length())) + " Boat with Chest";
        }
        if (key.endsWith(CHEST_RAFT)) {
            return words(key.substring(0, key.length() - CHEST_RAFT.length())) + " Raft with Chest";
        }
        return words(key);
    }

    /** The name of an item entity. */
    static String of(ItemStack stack) {
        return stack.effectiveName() instanceof TranslatableComponent
                ? words(stack.getType().getKey().getKey()) : Text.toLegacy(stack.effectiveName());
    }

    private static String words(String key) {
        StringBuilder out = new StringBuilder(key.length());
        boolean start = true;
        for (char c : key.toCharArray()) {
            if (c == '_') {
                out.append(' ');
                start = true;
            } else {
                out.append(start ? Character.toUpperCase(c) : c);
                start = false;
            }
        }
        return out.toString();
    }
}

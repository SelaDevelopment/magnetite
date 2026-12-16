package dev.magnetite.bridge.inventory;

import java.util.Map;
import java.util.Set;
import net.kyori.adventure.text.Component;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** Names that depend on what an item holds. */
public final class ItemNames {

    private static final Set<String> POTIONS = Set.of("potion", "splash_potion", "lingering_potion", "tipped_arrow");

    private ItemNames() {
    }

    /** Returns the name of an item without its custom name. */
    public static Component of(ItemStack stack) {
        return ItemCodec.unwrap(stack) instanceof MagnetiteItemStack own ? own.itemName()
                : Component.translatable(stack.translationKey());
    }

    /** Returns the name that the components of an item give it. */
    static @Nullable Component of(String item, String key, Map<String, Object> components) {
        if (POTIONS.contains(item)) {
            Object potion = components.get("minecraft:potion_contents");
            return potion == null ? null : Component.translatable(key + ".effect." + effect(potion));
        }
        return switch (item) {
            case "compass" -> components.containsKey("minecraft:lodestone_tracker")
                    ? Component.translatable("item.minecraft.lodestone_compass") : null;
            case "player_head" -> {
                Object profile = components.get("minecraft:profile");
                Object owner = profile instanceof Map<?, ?> saved ? saved.get("name") : profile;
                yield owner instanceof String name
                        ? Component.translatable(key + ".named", Component.text(name)) : null;
            }
            case "shield" -> components.get("minecraft:base_color") instanceof String color
                    ? Component.translatable(key + "." + color) : null;
            default -> null;
        };
    }

    // The long and strong forms of a potion share its name.
    private static String effect(Object contents) {
        Object potion = contents;
        if (contents instanceof Map<?, ?> saved) {
            if (saved.get("custom_name") instanceof String own) {
                return own;
            }
            potion = saved.get("potion");
        }
        if (!(potion instanceof String name)) {
            return "empty";
        }
        String path = name.substring(name.indexOf(':') + 1);
        return path.startsWith("long_") ? path.substring("long_".length())
                : path.startsWith("strong_") ? path.substring("strong_".length()) : path;
    }
}

package dev.magnetite.bridge.registry;

import java.util.ArrayList;
import java.util.Collections;
import java.util.EnumSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import org.bukkit.Keyed;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Tag;
import org.bukkit.entity.EntityType;
import org.jspecify.annotations.Nullable;

/** A vanilla block or item tag from the Rust tag snapshot, read only and thread safe. */
public final class MaterialTag implements Tag<Material> {

    private final NamespacedKey key;
    private final Set<Material> values;

    private MaterialTag(NamespacedKey key, List<NamespacedKey> members) {
        this.key = key;
        Set<Material> materials = EnumSet.noneOf(Material.class);
        for (NamespacedKey member : members) {
            Material material = GameData.material(member);
            if (material != null) {
                materials.add(material);
            }
        }
        this.values = Collections.unmodifiableSet(materials);
    }

    // Bukkit names the block and item tag registries blocks and items.
    private static @Nullable String registryOf(String bukkitRegistry, Class<?> type) {
        if (type != Material.class) {
            return null;
        }
        return switch (bukkitRegistry) {
            case Tag.REGISTRY_BLOCKS -> GameData.BLOCK;
            case Tag.REGISTRY_ITEMS -> GameData.ITEM;
            default -> null;
        };
    }

    /** Finds a tag Rust knows, or null when Rust has no such tag. */
    public static <T extends Keyed> @Nullable Tag<T> find(String registry, NamespacedKey key, Class<T> type) {
        if (Tag.REGISTRY_ENTITY_TYPES.equals(registry) && type == EntityType.class) {
            EntityTypeTag tag = EntityTypeTag.find(key);
            return tag == null ? null : typed(tag);
        }
        String name = registryOf(registry, type);
        if (name == null) {
            return null;
        }
        List<NamespacedKey> members = GameData.get().tags(name).get(key);
        return members == null ? null : typed(new MaterialTag(key, members));
    }

    /** Returns every tag Rust knows in a registry. */
    public static <T extends Keyed> List<Tag<T>> all(String registry, Class<T> type) {
        String name = registryOf(registry, type);
        List<Tag<T>> out = new ArrayList<>();
        if (Tag.REGISTRY_ENTITY_TYPES.equals(registry) && type == EntityType.class) {
            for (EntityTypeTag tag : EntityTypeTag.all()) {
                out.add(typed(tag));
            }
        }
        if (name != null) {
            for (Map.Entry<NamespacedKey, List<NamespacedKey>> tag : GameData.get().tags(name).entrySet()) {
                out.add(typed(new MaterialTag(tag.getKey(), tag.getValue())));
            }
        }
        return out;
    }

    // Callers ask with the member class of the tag, checked before.
    @SuppressWarnings("unchecked")
    private static <T extends Keyed> Tag<T> typed(Tag<?> tag) {
        return (Tag<T>) tag;
    }

    @Override
    public NamespacedKey getKey() {
        return key;
    }

    @Override
    public boolean isTagged(Material item) {
        return values.contains(item);
    }

    @Override
    public Set<Material> getValues() {
        return values;
    }

    @Override
    public boolean equals(Object obj) {
        return obj instanceof MaterialTag other && other.key.equals(key) && other.values.equals(values);
    }

    @Override
    public int hashCode() {
        return key.hashCode();
    }

    @Override
    public String toString() {
        return "Tag[" + key + "]";
    }
}

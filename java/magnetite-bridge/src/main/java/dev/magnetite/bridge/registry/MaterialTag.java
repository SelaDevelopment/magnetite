package dev.magnetite.bridge.registry;

import com.google.common.base.Preconditions;
import io.papermc.paper.registry.RegistryKey;
import java.util.ArrayList;
import java.util.Collections;
import java.util.EnumSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import org.bukkit.Fluid;
import org.bukkit.GameEvent;
import org.bukkit.Keyed;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Tag;
import org.bukkit.damage.DamageType;
import org.bukkit.entity.EntityType;
import org.bukkit.tag.DamageTypeTags;
import org.jspecify.annotations.Nullable;

/** A vanilla block or item tag from the Rust tag snapshot. */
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

    // What the tags of a Bukkit tag registry hold.
    private static void check(String registry, Class<?> type) {
        Preconditions.checkArgument(registry != null, "registry cannot be null");
        Preconditions.checkArgument(type != null, "Class clazz cannot be null");
        Class<?> held = switch (registry) {
            case Tag.REGISTRY_BLOCKS, Tag.REGISTRY_ITEMS -> Material.class;
            case Tag.REGISTRY_FLUIDS -> Fluid.class;
            case Tag.REGISTRY_ENTITY_TYPES -> EntityType.class;
            case Tag.REGISTRY_GAME_EVENTS -> GameEvent.class;
            case DamageTypeTags.REGISTRY_DAMAGE_TYPES -> DamageType.class;
            default -> throw new IllegalArgumentException("Unknown tag registry " + registry);
        };
        Preconditions.checkArgument(type == held, "Tags of %s hold %s and not %s", registry, held, type);
    }

    // The registry whose own tags serve a Bukkit tag registry.
    private static @Nullable RegistryKey<? extends Keyed> keyed(String registry) {
        return switch (registry) {
            case Tag.REGISTRY_FLUIDS -> RegistryKey.FLUID;
            case Tag.REGISTRY_GAME_EVENTS -> RegistryKey.GAME_EVENT;
            case DamageTypeTags.REGISTRY_DAMAGE_TYPES -> RegistryKey.DAMAGE_TYPE;
            default -> null;
        };
    }

    private static Map<NamespacedKey, List<NamespacedKey>> materials(String registry) {
        return GameData.get().tags(registry.equals(Tag.REGISTRY_BLOCKS) ? GameData.BLOCK : GameData.ITEM);
    }

    /** Finds a tag Rust knows. */
    public static <T extends Keyed> @Nullable Tag<T> find(String registry, NamespacedKey key, Class<T> type) {
        check(registry, type);
        Preconditions.checkArgument(key != null, "NamespacedKey tag cannot be null");
        if (registry.equals(Tag.REGISTRY_ENTITY_TYPES)) {
            EntityTypeTag tag = EntityTypeTag.find(key);
            return tag == null ? null : typed(tag);
        }
        RegistryKey<? extends Keyed> own = keyed(registry);
        if (own != null) {
            List<NamespacedKey> members = GameData.get().tags(own.key().asString()).get(key);
            return members == null ? null : typed(new RegistryTag<>(own, key, members));
        }
        List<NamespacedKey> members = materials(registry).get(key);
        return members == null ? null : typed(new MaterialTag(key, members));
    }

    /** Returns every tag Rust knows in a registry. */
    public static <T extends Keyed> List<Tag<T>> all(String registry, Class<T> type) {
        check(registry, type);
        List<Tag<T>> out = new ArrayList<>();
        RegistryKey<? extends Keyed> own = keyed(registry);
        if (registry.equals(Tag.REGISTRY_ENTITY_TYPES)) {
            for (EntityTypeTag tag : EntityTypeTag.all()) {
                out.add(typed(tag));
            }
        } else if (own != null) {
            GameData.get().tags(own.key().asString())
                    .forEach((key, members) -> out.add(typed(new RegistryTag<>(own, key, members))));
        } else {
            materials(registry).forEach((key, members) -> out.add(typed(new MaterialTag(key, members))));
        }
        return List.copyOf(out);
    }

    // Callers ask with the member class of the tag.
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

package dev.magnetite.bridge.registry;

import dev.magnetite.bridge.inventory.ComponentRegistry;
import dev.magnetite.bridge.inventory.MagnetiteMenuType;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.lang.reflect.ParameterizedType;
import java.lang.reflect.Type;
import java.util.ArrayList;
import java.util.Collection;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.GameEvent;
import org.bukkit.GameRule;
import org.bukkit.Keyed;
import org.bukkit.MusicInstrument;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.block.BlockType;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.entity.memory.MemoryKey;
import org.bukkit.generator.structure.Structure;
import org.bukkit.generator.structure.StructureType;
import org.bukkit.inventory.ItemType;
import org.bukkit.inventory.MenuType;
import org.bukkit.potion.PotionEffectType;
import org.jspecify.annotations.Nullable;

/** The RegistryAccess service paper-api loads. */
@SuppressWarnings({"unchecked", "rawtypes", "deprecation", "removal"})
public final class MagnetiteRegistryAccess implements RegistryAccess {

    private static volatile @Nullable Map<RegistryKey<?>, Class<?>> types;

    private final Map<RegistryKey<?>, Registry<?>> registries = new ConcurrentHashMap<>();

    /** Creates the service. Called by the service loader. */
    public MagnetiteRegistryAccess() {
    }

    private static Map<RegistryKey<?>, Class<?>> types() {
        Map<RegistryKey<?>, Class<?>> known = types;
        if (known != null) {
            return known;
        }
        Map<RegistryKey<?>, Class<?>> out = new HashMap<>();
        for (Field field : RegistryKey.class.getDeclaredFields()) {
            if (!Modifier.isStatic(field.getModifiers()) || !RegistryKey.class.isAssignableFrom(field.getType())) {
                continue;
            }
            Type generic = field.getGenericType();
            if (!(generic instanceof ParameterizedType parameterized)) {
                continue;
            }
            Type argument = parameterized.getActualTypeArguments()[0];
            Class<?> type = argument instanceof Class<?> c ? c
                    : argument instanceof ParameterizedType p && p.getRawType() instanceof Class<?> raw ? raw : null;
            if (type == null) {
                continue;
            }
            try {
                out.put((RegistryKey<?>) field.get(null), type);
            } catch (IllegalAccessException e) {
                // Constants are public.
            }
        }
        types = out;
        return out;
    }

    /** The key of every registry. */
    public static Set<RegistryKey<?>> keys() {
        return types().keySet();
    }

    /** Lets every registry look for new entries. */
    static void refresh() {
        if (RegistryAccess.registryAccess() instanceof MagnetiteRegistryAccess access) {
            for (Registry<?> registry : access.registries.values()) {
                if (registry instanceof KeyedRegistry<?> keyed) {
                    keyed.refresh();
                }
            }
        }
    }

    /** Returns the registry of a Bukkit type. */
    public static <T extends Keyed> Registry<T> of(Class<T> type) {
        Registry<T> found = RegistryAccess.registryAccess() instanceof MagnetiteRegistryAccess access
                ? access.getRegistry(type) : null;
        if (found == null) {
            throw new IllegalArgumentException("Bukkit has no registry of " + type.getName());
        }
        return found;
    }

    /** Returns the key of the registry a value belongs to. */
    public static RegistryKey<?> of(Keyed value) {
        for (Map.Entry<RegistryKey<?>, Class<?>> entry : types().entrySet()) {
            if (entry.getValue().isInstance(value)) {
                return entry.getKey();
            }
        }
        throw new IllegalArgumentException("Bukkit has no registry of " + value.getClass().getName());
    }

    /** Returns the registry of a name. */
    public static Registry<?> named(String name) {
        for (RegistryKey<?> key : keys()) {
            if (key.key().value().equals(name)) {
                return RegistryAccess.registryAccess().getRegistry((RegistryKey<? extends Keyed>) key);
            }
        }
        throw new IllegalArgumentException("Bukkit has no registry " + name);
    }

    @Override
    public <T extends Keyed> @Nullable Registry<T> getRegistry(Class<T> type) {
        for (Map.Entry<RegistryKey<?>, Class<?>> entry : types().entrySet()) {
            if (entry.getValue() == type) {
                return getRegistry((RegistryKey<T>) entry.getKey());
            }
        }
        return null;
    }

    @Override
    public <T extends Keyed> Registry<T> getRegistry(RegistryKey<T> key) {
        Registry<?> existing = registries.get(key);
        if (existing != null) {
            return (Registry<T>) existing;
        }
        Registry<T> created = create(key);
        Registry<?> raced = registries.putIfAbsent(key, created);
        return raced != null ? (Registry<T>) raced : created;
    }

    private static <T extends Keyed> Registry<T> create(RegistryKey<T> key) {
        Class<?> type = types().get(key);
        if (type == null) {
            throw new IllegalArgumentException("Unknown registry " + key);
        }
        if (type.isEnum()) {
            return new KeyedRegistry<>(key, List.of((T[]) type.getEnumConstants()));
        }
        if (type == MemoryKey.class) {
            return new KeyedRegistry<>(key, (Collection<T>) (Collection) MemoryKey.values());
        }
        if (key == RegistryKey.DATA_COMPONENT_TYPE) {
            return (Registry<T>) (Registry) ComponentRegistry.get();
        }
        List<String> holders = new ArrayList<>();
        holders.add(type.getName());
        try {
            Class.forName(type.getName() + "s", false, MagnetiteRegistryAccess.class.getClassLoader());
            holders.add(type.getName() + "s");
        } catch (ClassNotFoundException | LinkageError e) {
            // No plural holder class for this type.
        }
        if (type.getName().equals("io.papermc.paper.datacomponent.DataComponentType")) {
            holders.add("io.papermc.paper.datacomponent.DataComponentTypes");
        }
        return new KeyedRegistry<>(key, holders, (KeyedRegistry.Factory<T>) factory(key, type));
    }

    private static KeyedRegistry.Factory<?> factory(RegistryKey<?> registry, Class<?> type) {
        if (type == ItemType.class) {
            return (key, ordinal) -> new MagnetiteItemType(key);
        }
        if (type == BlockType.class) {
            return (key, ordinal) -> new MagnetiteBlockType(key);
        }
        if (type == Enchantment.class) {
            return (key, ordinal) -> new KeyedEnchantment(key);
        }
        if (type == PotionEffectType.class) {
            return KeyedPotionEffectType::new;
        }
        if (type == GameRule.class) {
            return (key, ordinal) -> KeyedGameRule.forKey(key);
        }
        if (type == GameEvent.class) {
            return (key, ordinal) -> new KeyedSimpleEntries.KeyedGameEvent(key);
        }
        if (type == StructureType.class) {
            return (key, ordinal) -> new KeyedSimpleEntries.KeyedStructureType(key);
        }
        if (type == Structure.class) {
            return (key, ordinal) -> new KeyedSimpleEntries.KeyedStructure(key);
        }
        if (type == MusicInstrument.class) {
            return (key, ordinal) -> new KeyedSimpleEntries.KeyedMusicInstrument(key);
        }
        if (type == MenuType.class) {
            return (key, ordinal) -> new MagnetiteMenuType(key);
        }
        if (type.isInterface()) {
            String path = registry.key().value();
            String prefix = path.substring(path.lastIndexOf('/') + 1);
            return (NamespacedKey key, int ordinal) -> KeyedProxy.create((Class<Keyed>) type, key, ordinal, prefix);
        }
        return (key, ordinal) -> {
            throw new UnsupportedOperationException("Magnetite has no registry entries for " + type.getName());
        };
    }
}

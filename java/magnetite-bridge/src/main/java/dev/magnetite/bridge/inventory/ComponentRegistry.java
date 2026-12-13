package dev.magnetite.bridge.inventory;

import io.papermc.paper.datacomponent.DataComponentType;
import io.papermc.paper.registry.tag.Tag;
import io.papermc.paper.registry.tag.TagKey;
import java.util.Collection;
import java.util.Collections;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.NoSuchElementException;
import java.util.Set;
import java.util.logging.Level;
import java.util.logging.Logger;
import java.util.stream.Stream;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.jspecify.annotations.Nullable;

/** The data component type registry. */
public final class ComponentRegistry implements Registry<DataComponentType> {

    private static final Logger LOGGER = Logger.getLogger("Magnetite");
    private static final ComponentRegistry INSTANCE = new ComponentRegistry();

    private volatile @Nullable Map<NamespacedKey, ComponentType> types;

    private ComponentRegistry() {
    }

    /** Returns the registry. */
    public static ComponentRegistry get() {
        return INSTANCE;
    }

    private Map<NamespacedKey, ComponentType> types() {
        Map<NamespacedKey, ComponentType> known = types;
        if (known != null) {
            return known;
        }
        synchronized (this) {
            known = types;
            if (known == null) {
                known = load();
                types = known;
            }
            return known;
        }
    }

    private static Map<NamespacedKey, ComponentType> load() {
        Map<NamespacedKey, ComponentType> out = new LinkedHashMap<>();
        try {
            ComponentStore.types().forEach((name, persistent) -> {
                NamespacedKey key = NamespacedKey.fromString(name);
                if (key != null) {
                    out.put(key, ComponentType.of(key, persistent));
                }
            });
        } catch (RuntimeException e) {
            LOGGER.log(Level.WARNING, "Could not read the data component types, using the Paper ones", e);
        }
        // The Paper types, for a table without the host call.
        Set<String> paper = new LinkedHashSet<>(ComponentAdapters.valuedNames());
        paper.addAll(ComponentAdapters.NON_VALUED);
        for (String name : paper) {
            NamespacedKey key = NamespacedKey.fromString(name);
            if (key != null && !out.containsKey(key)) {
                out.put(key, ComponentType.of(key, !ComponentAdapters.TRANSIENT.contains(name)));
            }
        }
        return Collections.unmodifiableMap(out);
    }

    /** Finds a type by its full component name. */
    @Nullable ComponentType byName(String name) {
        NamespacedKey key = NamespacedKey.fromString(name);
        return key == null ? null : types().get(key);
    }

    @Override
    public @Nullable DataComponentType get(NamespacedKey key) {
        return types().get(key);
    }

    @Override
    public NamespacedKey getKey(DataComponentType value) {
        return value.getKey();
    }

    @Override
    public boolean hasTag(TagKey<DataComponentType> key) {
        return false;
    }

    @Override
    public Tag<DataComponentType> getTag(TagKey<DataComponentType> key) {
        throw new NoSuchElementException("No tag " + key + " in the data component type registry");
    }

    @Override
    public Collection<Tag<DataComponentType>> getTags() {
        return List.of();
    }

    @Override
    public Stream<DataComponentType> stream() {
        return types().values().stream().map(DataComponentType.class::cast);
    }

    @Override
    public Stream<NamespacedKey> keyStream() {
        return types().keySet().stream();
    }

    @Override
    public int size() {
        return types().size();
    }

    @Override
    public Iterator<DataComponentType> iterator() {
        return stream().iterator();
    }

    @Override
    public String toString() {
        return "ComponentRegistry{" + size() + " types}";
    }
}

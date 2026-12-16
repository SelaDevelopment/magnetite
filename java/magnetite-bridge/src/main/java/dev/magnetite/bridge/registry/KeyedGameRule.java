package dev.magnetite.bridge.registry;

import com.google.gson.JsonElement;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.TagKey;
import java.lang.reflect.Field;
import java.lang.reflect.ParameterizedType;
import java.lang.reflect.Type;
import java.util.Set;
import net.kyori.adventure.key.Key;
import org.bukkit.FeatureFlag;
import org.bukkit.GameRule;
import org.bukkit.NamespacedKey;
import org.jspecify.annotations.Nullable;

/** Game rule registry entry whose value type comes from the matching GameRules constant. */
@SuppressWarnings({"deprecation", "removal"})
public final class KeyedGameRule<T> extends GameRule<T> {

    private final NamespacedKey key;
    private final Class<T> type;
    private final @Nullable T defaultValue;

    /** Creates a rule. A rule without a default value asks the host for it. */
    public KeyedGameRule(NamespacedKey key, Class<T> type, @Nullable T defaultValue) {
        this.key = key;
        this.type = type;
        this.defaultValue = defaultValue;
    }

    static KeyedGameRule<?> forKey(NamespacedKey key) {
        Class<?> type = declaredType(key);
        if (type == Integer.class) {
            return new KeyedGameRule<>(key, Integer.class, null);
        }
        return new KeyedGameRule<>(key, Boolean.class, null);
    }

    private static @Nullable Class<?> declaredType(NamespacedKey key) {
        try {
            Class<?> holder = Class.forName("org.bukkit.GameRules", false, KeyedGameRule.class.getClassLoader());
            Field field = holder.getDeclaredField(KeyedProxy.enumName(key));
            Type generic = field.getGenericType();
            if (generic instanceof ParameterizedType parameterized
                    && parameterized.getActualTypeArguments()[0] instanceof Class<?> argument) {
                return argument;
            }
        } catch (ReflectiveOperationException | LinkageError e) {
            return null;
        }
        return null;
    }

    @Override
    public NamespacedKey getKey() {
        return key;
    }

    @Override
    public boolean is(TypedKey<GameRule<T>> type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public boolean is(Key type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public boolean is(TagKey<GameRule<T>> type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public String getName() {
        return key.toString();
    }

    @Override
    public Set<FeatureFlag> requiredFeatures() {
        return key.getKey().equals("max_minecart_speed") ? Set.of(FeatureFlag.MINECART_IMPROVEMENTS) : Set.of();
    }

    @Override
    public Class<T> getType() {
        return type;
    }

    @Override
    public T getDefaultValue() {
        if (defaultValue != null) {
            return defaultValue;
        }
        JsonElement value = EntryData.of("game_rule", key).get("default");
        if (type == Integer.class) {
            return type.cast(value == null ? 0 : value.getAsInt());
        }
        return type.cast(value != null && value.getAsBoolean());
    }

    @Override
    public String translationKey() {
        return "gamerule." + key.getNamespace() + "." + key.getKey();
    }

    @Override
    public String toString() {
        return "GameRule[" + key + "]";
    }
}

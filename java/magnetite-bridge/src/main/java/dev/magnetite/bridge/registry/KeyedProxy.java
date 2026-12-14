package dev.magnetite.bridge.registry;

import io.papermc.paper.registry.RegistryElement;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.TagKey;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.Locale;
import net.kyori.adventure.key.Key;
import org.bukkit.NamespacedKey;
import org.bukkit.Sound;
import org.bukkit.damage.DamageType;
import org.jspecify.annotations.Nullable;

/** Registry entry built as a dynamic proxy, where default methods run and others throw. */
final class KeyedProxy implements InvocationHandler {

    private final Class<?> type;
    private final NamespacedKey key;
    private final int ordinal;
    private final String translationPrefix;

    private KeyedProxy(Class<?> type, NamespacedKey key, int ordinal, String translationPrefix) {
        this.type = type;
        this.key = key;
        this.ordinal = ordinal;
        this.translationPrefix = translationPrefix;
    }

    /** Creates an entry for an API interface. */
    static <T> T create(Class<T> type, NamespacedKey key, int ordinal, String translationPrefix) {
        // Constants may be declared with a narrower interface, such as MenuType.Typed.
        Class<?> declared = ApiConstants.fieldType(type, enumName(key));
        Class<?> shape = declared != null && declared.isInterface() && type.isAssignableFrom(declared) ? declared : type;
        Object proxy = Proxy.newProxyInstance(type.getClassLoader(), new Class<?>[] {shape},
                new KeyedProxy(type, key, ordinal, translationPrefix));
        return type.cast(proxy);
    }

    /** Returns the order of a proxy entry, or minus one for other objects. */
    static int ordinalOf(@Nullable Object entry) {
        if (entry != null && Proxy.isProxyClass(entry.getClass())
                && Proxy.getInvocationHandler(entry) instanceof KeyedProxy handler) {
            return handler.ordinal;
        }
        return -1;
    }

    /** Builds the enum style name of a key, upper case with dots turned into underscores. */
    static String enumName(NamespacedKey key) {
        return key.getKey().toUpperCase(Locale.ROOT).replace('.', '_').replace('/', '_');
    }

    @Override
    public @Nullable Object invoke(Object proxy, Method method, Object @Nullable [] args) throws Throwable {
        int count = args == null ? 0 : args.length;
        String name = method.getName();
        if (count == 0) {
            switch (name) {
                case "getKey", "key", "getKeyOrThrow", "getKeyOrNull" -> {
                    return key;
                }
                case "isRegistered" -> {
                    return true;
                }
                case "toString" -> {
                    return key.toString();
                }
                case "hashCode" -> {
                    return key.hashCode();
                }
                case "name" -> {
                    return enumName(key);
                }
                case "ordinal" -> {
                    return ordinal;
                }
                case "translationKey", "getTranslationKey" -> {
                    return translationPrefix + "." + key.getNamespace() + "." + key.getKey().replace('/', '.');
                }
                default -> {
                    // Falls through to defaults and the not implemented error.
                }
            }
            // A registered sound plays the sound of its own key, with the range of its volume.
            if (method.getDeclaringClass() == Sound.class) {
                if (name.equals("location")) {
                    return key;
                }
                if (name.equals("getFixedRange")) {
                    return null;
                }
            }
        } else if (count == 1 && args != null) {
            if (name.equals("equals")) {
                return proxy == args[0];
            }
            if (method.getDeclaringClass() == RegistryElement.class) {
                return switch (args[0]) {
                    case TypedKey<?> typed -> RegistryElements.is(key, typed);
                    case TagKey<?> tag -> RegistryElements.is(key, tag);
                    case Key other -> RegistryElements.is(key, other);
                    default -> false;
                };
            }
            if (name.equals("compareTo")) {
                return Integer.compare(ordinal, ordinalOf(args[0]));
            }
            if (name.equals("isEnabledByFeature")) {
                return true;
            }
        }
        if (count == 0 && type == DamageType.class) {
            Object answer = DamageTypeFacts.answer(key, name);
            if (answer != null) {
                return answer;
            }
        }
        if (method.isDefault()) {
            return InvocationHandler.invokeDefault(proxy, method, args);
        }
        throw new UnsupportedOperationException("Magnetite does not implement " + type.getSimpleName() + "." + name
                + " yet");
    }
}

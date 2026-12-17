package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;

import dev.magnetite.bridge.inventory.ItemMetaHandler;
import dev.magnetite.bridge.world.LooseStates;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.world.Timeline;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.lang.reflect.UndeclaredThrowableException;
import java.util.HashSet;
import java.util.Iterator;
import java.util.Set;
import java.util.TreeSet;
import org.bukkit.Art;
import org.bukkit.JukeboxSong;
import org.bukkit.Keyed;
import org.bukkit.Material;
import org.bukkit.attribute.Attribute;
import org.bukkit.damage.DamageType;

/** Calls every method of the objects plugins get and looks for the ones without code. */
@SuppressWarnings({"deprecation", "removal"})
final class ApiGapHarness {

    // The test server has no data for these.
    private static final Set<Class<?>> BARE = Set.of(Art.class, Attribute.class, DamageType.class, JukeboxSong.class,
            Timeline.class);

    private final Set<String> gaps = new TreeSet<>();
    private final Set<Class<?>> done = new HashSet<>();

    private ApiGapHarness() {
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        ApiGapHarness h = new ApiGapHarness();
        server.run(h::metas);
        server.run(h::states);
        server.run(h::entries);
        assertEquals(Set.of(), h.gaps, "every method has code behind it");
    }

    private Void metas() {
        for (Material material : Material.values()) {
            if (!material.isLegacy() && material.isItem()) {
                call(ItemMetaHandler.create(material));
            }
        }
        return null;
    }

    private Void states() {
        for (Material material : Material.values()) {
            if (!material.isLegacy() && material.isBlock()) {
                call(LooseStates.of(material));
            }
        }
        return null;
    }

    @SuppressWarnings("unchecked")
    private Void entries() throws IllegalAccessException {
        for (Field field : RegistryKey.class.getFields()) {
            if (field.get(null) instanceof RegistryKey<?> key) {
                Iterator<? extends Keyed> all = RegistryAccess.registryAccess()
                        .getRegistry((RegistryKey<? extends Keyed>) key).iterator();
                if (all.hasNext()) {
                    call(all.next());
                }
            }
        }
        return null;
    }

    private void call(Object target) {
        for (Class<?> shape : target.getClass().getInterfaces()) {
            if (shape.getName().startsWith("dev.magnetite.") || BARE.contains(shape) || !done.add(shape)) {
                continue;
            }
            for (Method method : shape.getMethods()) {
                if (!Modifier.isStatic(method.getModifiers()) && missing(target, method)) {
                    gaps.add(shape.getSimpleName() + "." + method.getName() + "/" + method.getParameterCount());
                }
            }
        }
    }

    private static boolean missing(Object target, Method method) {
        Object[] args = new Object[method.getParameterCount()];
        for (int i = 0; i < args.length; i++) {
            args[i] = zero(method.getParameterTypes()[i]);
        }
        try {
            method.invoke(target, args);
            return false;
        } catch (InvocationTargetException e) {
            Throwable t = e.getCause();
            while (t instanceof UndeclaredThrowableException || t instanceof InvocationTargetException) {
                t = t.getCause();
            }
            String message = t instanceof UnsupportedOperationException ? String.valueOf(t.getMessage()) : "";
            // Most blocks have no properties on the test server.
            return message.startsWith("Magnetite does not implement") && !message.contains(" BlockData.");
        } catch (IllegalAccessException | IllegalArgumentException e) {
            return false;
        }
    }

    private static Object zero(Class<?> type) {
        if (type == boolean.class) {
            return false;
        }
        if (type == char.class) {
            return 'a';
        }
        if (!type.isPrimitive()) {
            return null;
        }
        return type == int.class ? (Object) 0 : type == long.class ? (Object) 0L : type == double.class ? (Object) 0.0
                : type == float.class ? (Object) 0f : type == short.class ? (Object) (short) 0 : (Object) (byte) 0;
    }
}

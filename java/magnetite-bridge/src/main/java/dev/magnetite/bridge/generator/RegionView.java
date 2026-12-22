package dev.magnetite.bridge.generator;

import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.lang.reflect.Proxy;
import java.util.AbstractList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Set;
import org.bukkit.attribute.AttributeInstance;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** Something a method of a region entity returned that stays connected to the entity. */
final class RegionView implements InvocationHandler {

    private final GenEntity owner;
    private final List<HiddenCall.Step> path;

    private RegionView(GenEntity owner, List<HiddenCall.Step> path) {
        this.owner = owner;
        this.path = path;
    }

    /** Tells whether a value changes with its entity. */
    static boolean live(Object value) {
        return value instanceof AttributeInstance || value instanceof Inventory;
    }

    /** Makes a view that gets the value again for each call. */
    static Object of(GenEntity owner, List<HiddenCall.Step> path, Object value) {
        Set<Class<?>> shapes = new LinkedHashSet<>();
        for (Class<?> c = value.getClass(); c != null; c = c.getSuperclass()) {
            for (Class<?> shape : c.getInterfaces()) {
                if (Modifier.isPublic(shape.getModifiers()) && shape.getName().startsWith("org.bukkit.")) {
                    shapes.add(shape);
                }
            }
        }
        return Proxy.newProxyInstance(RegionView.class.getClassLoader(), shapes.toArray(new Class<?>[0]),
                new RegionView(owner, List.copyOf(path)));
    }

    @Override
    public @Nullable Object invoke(Object self, Method method, Object @Nullable [] args) throws Throwable {
        Object[] a = args == null ? new Object[0] : args;
        String n = method.getName();
        if (method.getDeclaringClass() == Object.class) {
            return switch (n) {
                case "hashCode" -> System.identityHashCode(self);
                case "equals" -> self == a[0];
                default -> "RegionView{" + path.getLast().method().getName() + " of " + owner + "}";
            };
        }
        if (n.equals("iterator") && self instanceof Inventory inventory) {
            int from = a.length == 0 ? 0 : (Integer) a[0];
            // A negative index counts from the end.
            return slots(inventory).listIterator(from < 0 ? inventory.getSize() + from + 1 : from);
        }
        if (method.isDefault()) {
            return InvocationHandler.invokeDefault(self, method, a);
        }
        return owner.remote(path, method, a);
    }

    private static List<@Nullable ItemStack> slots(Inventory inventory) {
        int size = inventory.getSize();
        return new AbstractList<>() {
            @Override
            public @Nullable ItemStack get(int slot) {
                return inventory.getItem(slot);
            }

            @Override
            public @Nullable ItemStack set(int slot, @Nullable ItemStack item) {
                ItemStack before = inventory.getItem(slot);
                inventory.setItem(slot, item);
                return before;
            }

            @Override
            public int size() {
                return size;
            }
        };
    }
}

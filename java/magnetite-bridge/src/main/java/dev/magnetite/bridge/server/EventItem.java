package dev.magnetite.bridge.server;

import dev.magnetite.bridge.inventory.ItemCodec;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Item;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** The item entity of an event. Its stack is the one the event carries until the event ends. */
final class EventItem implements InvocationHandler {

    private final Entity real;
    private final Item view;
    private final ItemStack before;
    private @Nullable ItemStack held;

    private EventItem(Entity real, ItemStack stack) {
        this.real = real;
        this.held = stack;
        this.before = stack.clone();
        this.view = (Item) Proxy.newProxyInstance(Item.class.getClassLoader(), new Class<?>[] {Item.class}, this);
    }

    /** Wraps an item entity. Other entities get no wrapper. */
    static @Nullable EventItem of(@Nullable Entity real, ItemStack stack) {
        return real instanceof Item ? new EventItem(real, stack) : null;
    }

    /** Returns the item entity for the event. */
    Item view() {
        return view;
    }

    /** Returns the stack while the event runs. */
    ItemStack stack() {
        return held == null ? before : held;
    }

    /** Sets the stack while the event runs. */
    void put(ItemStack stack) {
        held = stack;
    }

    /** True when plugins changed the stack. */
    boolean changed() {
        return !stack().equals(before);
    }

    /** Ends the event and returns the stack plugins left. */
    byte[] answer() {
        ItemStack left = stack();
        held = null;
        return ItemCodec.encode(left);
    }

    /** Ends the event and writes a changed stack to the entity. */
    void apply() {
        ItemStack left = held;
        held = null;
        if (left != null && !left.equals(before)) {
            ((Item) real).setItemStack(left);
        }
    }

    @Override
    public @Nullable Object invoke(Object proxy, Method method, Object @Nullable [] args) throws Throwable {
        ItemStack stack = held;
        if (stack != null && method.getName().equals("getItemStack")) {
            return stack;
        }
        if (stack != null && method.getName().equals("setItemStack") && args != null && args[0] instanceof ItemStack next) {
            held = next.clone();
            return null;
        }
        try {
            return method.invoke(real, args);
        } catch (InvocationTargetException e) {
            throw e.getCause();
        }
    }
}

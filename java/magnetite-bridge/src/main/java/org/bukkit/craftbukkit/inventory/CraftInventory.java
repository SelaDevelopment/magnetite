// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.inventory;

import dev.magnetite.bridge.base.ForwardingInventory;
import dev.magnetite.bridge.inventory.MagnetiteInventory;
import dev.magnetite.bridge.inventory.MenuTop;
import dev.magnetite.bridge.inventory.PluginMenu;
import dev.magnetite.bridge.vanilla.ContainerSlots;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.UndeclaredThrowableException;
import net.kyori.adventure.text.Component;
import net.minecraft.world.Container;
import org.bukkit.event.inventory.InventoryType;
import org.jspecify.annotations.Nullable;

/** The Bukkit side of a Minecraft container. */
public class CraftInventory extends ForwardingInventory implements MenuTop {

    /** The container. */
    protected final Container inventory;
    private final MagnetiteInventory shown;

    /** Shows a container as a chest. */
    public CraftInventory(Container inventory) {
        this(inventory, InventoryType.CHEST);
    }

    /** Shows a container as an inventory of a type. */
    protected CraftInventory(Container inventory, InventoryType type) {
        this.inventory = inventory;
        this.shown = MagnetiteInventory.over(null, type, inventory.getContainerSize(), new ContainerSlots(inventory));
    }

    /** Returns the container. */
    public Container getInventory() {
        return inventory;
    }

    @Override
    protected @Nullable Object forward(Method method, Object[] args) {
        try {
            return method.invoke(shown, args);
        } catch (InvocationTargetException e) {
            switch (e.getCause()) {
                case RuntimeException failed -> throw failed;
                case Error failed -> throw failed;
                default -> throw new UndeclaredThrowableException(e.getCause());
            }
        } catch (IllegalAccessException e) {
            throw new IllegalStateException(e);
        }
    }

    @Override
    public @Nullable PluginMenu menu() {
        return shown.menu();
    }

    @Override
    public Component title() {
        return shown.title();
    }

    @Override
    public void openFor(int player, String titleJson, int code) {
        shown.openFor(player, titleJson, code);
    }

    @Override
    public boolean equals(@Nullable Object other) {
        return other instanceof CraftInventory craft && craft.inventory.equals(inventory);
    }

    @Override
    public int hashCode() {
        return inventory.hashCode();
    }
}

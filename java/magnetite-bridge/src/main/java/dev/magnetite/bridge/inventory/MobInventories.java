package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import org.bukkit.entity.AbstractHorse;
import org.bukkit.entity.AbstractNautilus;
import org.bukkit.entity.Horse;
import org.bukkit.entity.Llama;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.ArmoredSaddledMountInventory;
import org.bukkit.inventory.HorseInventory;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.LlamaInventory;
import org.bukkit.inventory.SaddledHorseInventory;
import org.jspecify.annotations.Nullable;

/** Inventories of mobs. */
public final class MobInventories {

    private static final int SADDLE = 0;
    private static final int BODY = 1;

    private MobInventories() {
    }

    /** Reads and writes the slots of one mob. */
    private record Mirror(int id) implements SlotStore.Mirror {

        @Override
        public MenuPlace place() {
            return MenuPlace.entity(id);
        }

        @Override
        public byte @Nullable [][] read() {
            HostCall.Result r = HostCall.call(HostCall.MOB_ITEMS, 0, new Wire.Writer().i32(id).i32(0).toBytes());
            if (!r.ok()) {
                return null;
            }
            Wire.Reader in = r.reader();
            int count = in.i32();
            byte[][] out = new byte[count][];
            for (int i = 0; i < count; i++) {
                out[i] = in.bytes();
            }
            return out;
        }

        @Override
        public void write(int slot, byte[] item) {
            HostCall.call(HostCall.MOB_ITEMS, 0, new Wire.Writer().i32(id).i32(1).i32(slot).bytes(item).toBytes());
        }
    }

    /** Opens the inventory of a mob. */
    public static @Nullable Inventory of(int id, InventoryHolder holder) {
        if (!HostCall.available()) {
            return null;
        }
        Mirror mirror = new Mirror(id);
        byte[][] slots = mirror.read();
        if (slots == null) {
            return null;
        }
        Inventory plain = new MagnetiteInventory(holder, InventoryType.CHEST, new SlotStore(slots.length, mirror));
        Class<?>[] shape;
        if (holder instanceof Horse) {
            shape = new Class<?>[] {HorseInventory.class, SaddledHorseInventory.class};
        } else if (holder instanceof Llama) {
            shape = new Class<?>[] {LlamaInventory.class};
        } else if (holder instanceof AbstractHorse) {
            shape = new Class<?>[] {SaddledHorseInventory.class};
        } else if (holder instanceof AbstractNautilus) {
            shape = new Class<?>[] {ArmoredSaddledMountInventory.class};
        } else {
            return plain;
        }
        return (Inventory) Proxy.newProxyInstance(MobInventories.class.getClassLoader(), shape, new Mount(plain));
    }

    /** Returns the plain inventory behind the typed one of a mount. */
    static Inventory plain(Inventory inventory) {
        return Proxy.isProxyClass(inventory.getClass())
                && Proxy.getInvocationHandler(inventory) instanceof Mount mount ? mount.plain() : inventory;
    }

    /** Makes a sulfur cube swallow a stack. */
    public static boolean swallow(int id, @Nullable ItemStack item) {
        HostCall.Result r = HostCall.call(HostCall.MOB_ITEMS, 0,
                new Wire.Writer().i32(id).i32(2).bytes(ItemCodec.encode(item)).toBytes());
        return r.ok() && r.reader().i32() != 0;
    }

    /** Answers the saddle, armor and decor methods of a mount inventory by slot. */
    private record Mount(Inventory plain) implements InvocationHandler {

        @Override
        public @Nullable Object invoke(Object proxy, Method m, @Nullable Object @Nullable [] args) throws Throwable {
            switch (m.getName()) {
                case "getSaddle" -> {
                    return plain.getItem(SADDLE);
                }
                case "setSaddle" -> {
                    plain.setItem(SADDLE, (ItemStack) args[0]);
                    return null;
                }
                case "getArmor", "getDecor" -> {
                    return plain.getItem(BODY);
                }
                case "setArmor", "setDecor" -> {
                    plain.setItem(BODY, (ItemStack) args[0]);
                    return null;
                }
                case "equals" -> {
                    return proxy == args[0];
                }
                case "hashCode" -> {
                    return System.identityHashCode(proxy);
                }
                case "toString" -> {
                    return "MobInventory" + plain.getContents().length;
                }
                default -> {
                    try {
                        return m.invoke(plain, args);
                    } catch (InvocationTargetException e) {
                        throw e.getCause();
                    }
                }
            }
        }
    }
}

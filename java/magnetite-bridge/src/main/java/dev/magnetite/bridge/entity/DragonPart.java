package dev.magnetite.bridge.entity;

import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.HashSet;
import java.util.Objects;
import java.util.UUID;
import org.bukkit.Location;
import org.bukkit.entity.EnderDragon;
import org.bukkit.entity.EnderDragonPart;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.util.BoundingBox;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** One part of the body of an ender dragon. */
public final class DragonPart implements InvocationHandler {

    /** The type Rust gives the record of a part. */
    static final String TYPE = "magnetite:dragon_part";

    /** How many parts a dragon has. */
    static final int COUNT = 8;

    // Width and height of each part from the head to the wings.
    private static final double[][] SIZES = {{1, 1}, {3, 3}, {5, 3}, {2, 2}, {2, 2}, {2, 2}, {4, 2}, {4, 2}};

    private final EnderDragon parent;
    private final int part;

    private DragonPart(EnderDragon parent, int part) {
        this.parent = parent;
        this.part = part;
    }

    /** Wraps a part of a dragon. */
    static EnderDragonPart of(EnderDragon parent, int part) {
        return (EnderDragonPart) Proxy.newProxyInstance(EnderDragonPart.class.getClassLoader(),
                new Class<?>[] {EnderDragonPart.class}, new DragonPart(parent, Objects.checkIndex(part, COUNT)));
    }

    private int id() {
        return parent.getEntityId() + 1 + part;
    }

    private Location location() {
        double[] at = {0, 0, 0};
        String[] all = MobState.text(parent.getEntityId(), "parts").split(";");
        if (part < all.length) {
            String[] c = all[part].split(",");
            for (int i = 0; i < 3 && c.length == 3; i++) {
                at[i] = Double.parseDouble(c[i]);
            }
        }
        return new Location(parent.getWorld(), at[0], at[1], at[2]);
    }

    @Override
    public @Nullable Object invoke(Object proxy, Method method, Object @Nullable [] args) throws Throwable {
        Object[] a = args == null ? new Object[0] : args;
        double width = SIZES[part][0];
        double height = SIZES[part][1];
        switch (method.getName()) {
            case "getParent" -> {
                return parent;
            }
            case "getEntityId", "hashCode" -> {
                return id();
            }
            case "getUniqueId" -> {
                UUID of = parent.getUniqueId();
                return new UUID(of.getMostSignificantBits(), of.getLeastSignificantBits() + 1 + part);
            }
            case "getType" -> {
                return EntityType.ENDER_DRAGON;
            }
            case "equals" -> {
                return proxy == a[0] || a[0] instanceof Entity other && other.getEntityId() == id();
            }
            case "toString" -> {
                return "DragonPart{" + part + " of " + parent + "}";
            }
            case "getLocation" -> {
                Location at = location();
                if (a.length == 1 && a[0] instanceof Location into) {
                    into.setWorld(at.getWorld());
                    into.set(at.getX(), at.getY(), at.getZ());
                    into.setYaw(0);
                    into.setPitch(0);
                    return into;
                }
                return a.length == 1 ? null : at;
            }
            case "getX" -> {
                return location().getX();
            }
            case "getY" -> {
                return a.length == 1 ? location().getY() + height * (double) a[0] : location().getY();
            }
            case "getZ" -> {
                return location().getZ();
            }
            case "getYaw", "getPitch" -> {
                return 0F;
            }
            case "getWidth" -> {
                return width;
            }
            case "getHeight" -> {
                return height;
            }
            case "getBoundingBox" -> {
                Location at = location();
                return new BoundingBox(at.getX() - width / 2, at.getY(), at.getZ() - width / 2,
                        at.getX() + width / 2, at.getY() + height, at.getZ() + width / 2);
            }
            case "getVelocity" -> {
                return new Vector();
            }
            // A part belongs to its dragon and never joins the world by itself.
            case "isInWorld" -> {
                return false;
            }
            case "getTicksLived" -> {
                return 0;
            }
            case "getEntitySpawnReason" -> {
                return null;
            }
            case "getScoreboardTags" -> {
                return new HashSet<String>();
            }
            // The dragon puts its parts back on the next tick.
            case "setVelocity", "remove", "setRotation" -> {
                return null;
            }
            case "teleport" -> {
                return false;
            }
            default -> {
                if (method.isDefault()) {
                    return InvocationHandler.invokeDefault(proxy, method, a);
                }
                return ask(method, a);
            }
        }
    }

    // Everything else is the matter of the whole dragon.
    private @Nullable Object ask(Method method, Object[] a) throws Throwable {
        try {
            return method.invoke(parent, a);
        } catch (InvocationTargetException e) {
            throw e.getCause();
        }
    }
}

package dev.magnetite.bridge.entity;

import io.papermc.paper.entity.TeleportFlag;
import java.util.EnumSet;
import java.util.Set;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Player;
import org.bukkit.event.entity.EntityTeleportEvent;
import org.bukkit.event.player.PlayerTeleportEvent;
import org.bukkit.event.player.PlayerTeleportEvent.TeleportCause;
import org.jspecify.annotations.Nullable;

/** Events and flags of teleports. */
public final class Teleports {
    private Teleports() {}

    /** The relative flags among the given ones with or without those of the position. */
    static Set<TeleportFlag.Relative> relative(TeleportFlag @Nullable [] flags, boolean position) {
        EnumSet<TeleportFlag.Relative> out = EnumSet.noneOf(TeleportFlag.Relative.class);
        for (TeleportFlag flag : flags != null ? flags : new TeleportFlag[0]) {
            if (flag instanceof TeleportFlag.Relative r && (position || bit(r) > 4)) {
                out.add(r);
            }
        }
        return out;
    }

    /** The flags as bits of the position packet. */
    static int bits(Set<TeleportFlag.Relative> flags) {
        int bits = 0;
        for (TeleportFlag.Relative flag : flags) {
            bits |= bit(flag);
        }
        return bits;
    }

    /** The relative flags of bits of the position packet. */
    public static Set<TeleportFlag.Relative> relative(int bits) {
        EnumSet<TeleportFlag.Relative> out = EnumSet.noneOf(TeleportFlag.Relative.class);
        for (TeleportFlag.Relative flag : TeleportFlag.Relative.values()) {
            if ((bits & bit(flag)) != 0) {
                out.add(flag);
            }
        }
        return out;
    }

    private static int bit(TeleportFlag.Relative flag) {
        return switch (flag) {
            case POSITION_X -> 1;
            case POSITION_Y -> 1 << 1;
            case POSITION_Z -> 1 << 2;
            case VELOCITY_X -> 1 << 5;
            case VELOCITY_Y -> 1 << 6;
            case VELOCITY_Z -> 1 << 7;
            case VELOCITY_ROTATION -> 1 << 8;
        };
    }

    /** Asks plugins about a teleport of an entity and its riders. Null when cancelled. */
    static Location ask(Entity entity, Location target) {
        Location from = entity.getLocation();
        Location to = target.clone();
        if (EntityTeleportEvent.getHandlerList().getRegisteredListeners().length > 0) {
            EntityTeleportEvent event = new EntityTeleportEvent(entity, from, target.clone());
            Bukkit.getPluginManager().callEvent(event);
            to = event.isCancelled() ? null : event.getTo();
        }
        if (to == null) {
            return null;
        }
        if (to.getWorld() == null) {
            to.setWorld(from.getWorld());
        }
        for (Entity rider : entity.getPassengers()) {
            Location at = rider.getLocation();
            Location next = at.clone().add(to.getX() - from.getX(), to.getY() - from.getY(), to.getZ() - from.getZ());
            next.setWorld(to.getWorld());
            next.setYaw(to.getYaw() + at.getYaw() - from.getYaw());
            next.setPitch(to.getPitch() + at.getPitch() - from.getPitch());
            if (rider instanceof Player player) {
                PlayerTeleportEvent event = new PlayerTeleportEvent(player, at, next, TeleportCause.PLUGIN, Set.of());
                Bukkit.getPluginManager().callEvent(event);
            } else {
                ask(rider, next);
            }
        }
        return to;
    }
}

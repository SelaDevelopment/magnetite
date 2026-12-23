package dev.magnetite.bridge.entity;

import org.bukkit.Location;
import org.bukkit.entity.Entity;
import org.bukkit.plugin.Plugin;

/** Server hooks of the common entity API of non player entities. */
public final class EntityApis {

    private EntityApis() {
    }

    /** Runs the entity scheduler tasks of non player entities on the server thread. */
    public static void tickSchedulers(long tick) {
        EntityApi.tickSchedulers(tick);
    }

    /** Puts an entity at a place without an event. */
    public static void move(Entity entity, Location to) {
        if (HandledEntity.handlerOf(entity) instanceof MagnetiteMob mob) {
            mob.move(to, 0);
        }
    }

    /** Cancels every entity scheduler task of a plugin on non player entities. */
    public static void cancelSchedulers(Plugin plugin) {
        EntityApi.cancelSchedulers(plugin);
    }
}

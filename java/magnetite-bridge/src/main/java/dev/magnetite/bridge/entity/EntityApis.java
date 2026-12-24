package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import org.bukkit.Location;
import org.bukkit.damage.DamageSource;
import org.bukkit.entity.Entity;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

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

    /** Tells Rust what the plugin class of an entity answers itself. */
    public static void answers(Entity entity, int what) {
        EntityHost.action(entity.getEntityId(), EntityHost.OWN_CLASS, new byte[0], what);
    }

    /** Damages an entity whose plugin class knows of the hit. */
    public static void damage(Entity entity, double amount, DamageSource source) {
        EntityState.damage(entity.getEntityId(), amount, source, true);
        refresh(entity);
    }

    /** Ends the life of an entity whose plugin class knows of it. */
    public static void end(Entity entity, DamageSource source) {
        EntityState.kill(entity.getEntityId(), source, true);
        refresh(entity);
    }

    /** Does what the parent of a plugin class does while Rust asks the class. Returns null when nobody asks. */
    public static @Nullable Boolean asParent(Entity entity, int what, double amount, @Nullable DamageSource other) {
        Wire.Writer w = EntityHost.query(entity.getEntityId(), EntityHost.Q_AS_PARENT).i32(what)
                .i64(EntityHost.bits(amount)).text(other == null ? "" : other.getDamageType().getKey().toString());
        if (other != null) {
            w.i32(id(other.getCausingEntity())).i32(id(other.getDirectEntity()));
        }
        HostCall.Result r = EntityHost.ask(w);
        refresh(entity);
        return r.ok() ? r.reader().i32() != 0 : null;
    }

    private static int id(@Nullable Entity entity) {
        return entity == null ? -1 : entity.getEntityId();
    }

    /** Lets the next read ask Rust again. */
    public static void refresh(Entity entity) {
        if (HandledEntity.handlerOf(entity) instanceof MagnetiteMob mob) {
            mob.refresh();
        }
    }

    /** Cancels every entity scheduler task of a plugin on non player entities. */
    public static void cancelSchedulers(Plugin plugin) {
        EntityApi.cancelSchedulers(plugin);
    }
}

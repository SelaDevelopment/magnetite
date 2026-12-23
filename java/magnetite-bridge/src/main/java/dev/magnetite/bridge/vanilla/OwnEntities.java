package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.entity.EntityApis;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.logging.Level;
import java.util.logging.Logger;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.entity.EntityInLevelCallback;
import net.minecraft.world.phys.Vec3;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** Runs the tick of the entity classes that plugins write. */
public final class OwnEntities {

    private static final String MINECRAFT = "net.minecraft.";
    private static final String TICK = "tick";

    private static final Map<Integer, Own> LIVE = new ConcurrentHashMap<>();
    // Minecraft classes whose tick leaves the work to Rust.
    private static final Set<String> QUIET = ConcurrentHashMap.newKeySet();

    private static volatile @Nullable Entity ticking;

    private OwnEntities() {
    }

    /** The entity of the server behind a plugin class. */
    interface Body {

        /** Tells whether the entity is still in the world it joined. */
        boolean present();

        /** Tells whether the entity ticks now. */
        boolean ticks();

        /** Returns the place. */
        Location place();

        /** Returns the velocity. */
        Vector speed();

        /** Puts the entity at a place. */
        void move(Location to);

        /** Sets the velocity. */
        void push(Vector speed);
    }

    private record Joined(CraftEntity bukkit, World world) implements Body {

        @Override
        public boolean present() {
            return bukkit.isValid() && bukkit.getWorld() == world;
        }

        @Override
        public boolean ticks() {
            return bukkit.isTicking() && !Bukkit.getServerTickManager().isFrozen(bukkit);
        }

        @Override
        public Location place() {
            return bukkit.getLocation();
        }

        @Override
        public Vector speed() {
            return bukkit.getVelocity();
        }

        @Override
        public void move(Location to) {
            EntityApis.move(bukkit, to);
        }

        @Override
        public void push(Vector speed) {
            bukkit.setVelocity(speed);
        }
    }

    /** One entity of a plugin class. */
    record Own(Entity entity, Body body, boolean runs) {

        /** Runs one tick and tells whether the entity stays. */
        boolean tick() {
            if (entity.isRemoved()) {
                return false;
            }
            if (!body.present()) {
                leave();
                return false;
            }
            if (!body.ticks()) {
                return true;
            }
            entity.commonTick();
            Location at = body.place();
            Vector speed = body.speed();
            entity.setPos(at.getX(), at.getY(), at.getZ());
            entity.setYRot(at.getYaw());
            entity.setXRot(at.getPitch());
            entity.setDeltaMovement(speed.getX(), speed.getY(), speed.getZ());
            if (!runs) {
                return true;
            }
            Vec3 place = entity.position();
            float yaw = entity.getYRot();
            float pitch = entity.getXRot();
            Vec3 before = entity.getDeltaMovement();
            ticking = entity;
            try {
                entity.tick();
            } finally {
                ticking = null;
            }
            if (entity.isRemoved()) {
                return false;
            }
            Vec3 now = entity.position();
            if (!now.equals(place) || entity.getYRot() != yaw || entity.getXRot() != pitch) {
                body.move(new Location(at.getWorld(), now.x, now.y, now.z, entity.getYRot(), entity.getXRot()));
            }
            Vec3 after = entity.getDeltaMovement();
            if (!after.equals(before)) {
                body.push(new Vector(after.x, after.y, after.z));
            }
            return true;
        }

        // The real entity is gone already.
        private void leave() {
            Location last = body.place();
            boolean loaded = last.getWorld() != null && last.isChunkLoaded();
            entity.setLevelCallback(EntityInLevelCallback.NULL);
            entity.setRemoved(loaded ? Entity.RemovalReason.DISCARDED : Entity.RemovalReason.UNLOADED_TO_CHUNK);
        }
    }

    /** Follows an entity of a plugin class that joined its world. */
    static void add(Entity entity, CraftEntity bukkit) {
        if (!entity.getClass().getName().startsWith(MINECRAFT)) {
            LIVE.put(bukkit.getEntityId(),
                    new Own(entity, new Joined(bukkit, bukkit.getWorld()), runs(entity.getClass())));
        }
    }

    /** Tells whether the tick of a class can run without a second simulation. */
    static boolean runs(Class<?> type) {
        if (tickOf(type).startsWith(MINECRAFT)) {
            return false;
        }
        Class<?> game = type;
        while (!game.getName().startsWith(MINECRAFT)) {
            game = game.getSuperclass();
        }
        boolean quiet = QUIET.contains(tickOf(game));
        if (!quiet) {
            Logger.getLogger("Magnetite").warning("The tick of the entity class " + type.getName()
                    + " does not run because its plugin was not there when the server started");
        }
        return quiet;
    }

    // The class that writes the tick a class has.
    private static String tickOf(Class<?> type) {
        try {
            return type.getMethod(TICK).getDeclaringClass().getName();
        } catch (NoSuchMethodException e) {
            throw new IllegalStateException(e);
        }
    }

    /** Runs one tick of every entity. */
    public static void tick() {
        LIVE.values().removeIf(own -> {
            try {
                return !own.tick();
            } catch (RuntimeException | LinkageError e) {
                Logger.getLogger("Magnetite").log(Level.SEVERE, "The tick of the entity class "
                        + own.entity.getClass().getName() + " failed and does not run again", e);
                return true;
            }
        });
    }

    /** Tells whether Rust does the tick of an entity already. */
    public static boolean simulated(Entity entity) {
        return ticking == entity;
    }

    /** Notes the classes whose tick was changed. */
    static void check(ClassPatch patch, Set<String> types) {
        types.stream().filter(patch::defined).map(type -> type.replace('/', '.')).forEach(QUIET::add);
    }
}

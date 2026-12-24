package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.Epoch;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.EntityApis;
import dev.magnetite.bridge.entity.Unspawned;
import dev.magnetite.bridge.nbt.Nbt;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.resources.Identifier;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.util.ProblemReporter;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.projectile.Projectile;
import net.minecraft.world.level.entity.EntityInLevelCallback;
import net.minecraft.world.level.storage.TagValueInput;
import net.minecraft.world.level.storage.TagValueOutput;
import org.bukkit.NamespacedKey;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.entity.LivingEntity;
import org.bukkit.event.entity.CreatureSpawnEvent.SpawnReason;
import org.bukkit.projectiles.ProjectileSource;
import org.jspecify.annotations.Nullable;

/** The Minecraft copy of an entity. */
public final class LiveEntity {

    private final CraftEntity bukkit;
    private @Nullable Entity copy;
    private byte @Nullable [] seen;
    private long readAt = Long.MIN_VALUE;

    /** Starts without a copy. */
    public LiveEntity(CraftEntity bukkit) {
        this.bukkit = bukkit;
    }

    /** Starts with the Minecraft entity a plugin made. */
    public LiveEntity(CraftEntity bukkit, Entity made) {
        this.bukkit = bukkit;
        this.copy = made;
    }

    /** Returns the copy with the current data. */
    public Entity current() {
        long now = Epoch.now();
        Entity known = copy;
        if (known != null && (readAt == now || Unspawned.waits(bukkit))) {
            return known;
        }
        HostCall.Result r = HostCall.call(HostCall.MOB_DATA, 0,
                new Wire.Writer().i32(bukkit.getEntityId()).i32(1).toBytes());
        if (known == null && r.code() == Abi.NOT_NOW && !ServerThread.isCurrent()) {
            return ServerThread.ask(this::current);
        }
        readAt = now;
        byte[] data = null;
        if (r.ok()) {
            Wire.Reader in = r.reader();
            in.text();
            data = in.bytes();
        }
        if (known != null && (data == null || Arrays.equals(data, seen))) {
            return known;
        }
        seen = data;
        if (known == null) {
            known = create(bukkit);
            copy = known;
        }
        OwnEntities.Own own = OwnEntities.of(known);
        if (own != null) {
            own.refresh(data);
        } else if (data != null) {
            fill(known, Tags.read(data));
        }
        known.setId(bukkit.getEntityId());
        known.setUUID(bukkit.getUniqueId());
        return known;
    }

    /** Brings the copy of an entity up to date. A copy of an entity that is gone is gone too. */
    static void refresh(Entity copy) {
        CraftEntity known = BukkitMembers.linked(copy);
        if (known == null || copy.isRemoved() || copy instanceof ServerPlayer || Unspawned.waits(known)
                || OwnEntities.of(copy) != null) {
            return;
        }
        if (known.isInWorld()) {
            known.getHandle();
        } else {
            copy.setLevelCallback(EntityInLevelCallback.NULL);
            copy.setRemoved(Entity.RemovalReason.KILLED);
        }
    }

    /** Returns the saved data of an entity. */
    static CompoundTag saved(Entity entity) {
        TagValueOutput out = TagValueOutput.createWithContext(ProblemReporter.DISCARDING, entity.registryAccess());
        entity.saveWithoutId(out);
        return out.buildResult();
    }

    // A copy makes no sounds in the world.
    static void fill(Entity copy, CompoundTag data) {
        Runnable load = () -> copy.load(TagValueInput.create(ProblemReporter.DISCARDING, copy.registryAccess(),
                data));
        if (copy.level() instanceof WorldLevel level) {
            level.quietly(load);
        } else {
            load.run();
        }
    }

    private static Entity create(CraftEntity bukkit) {
        NamespacedKey key = bukkit.getType().getKey();
        Entity made = BuiltInRegistries.ENTITY_TYPE
                .getValue(Identifier.fromNamespaceAndPath(key.getNamespace(), key.getKey()))
                .create(((CraftWorld) bukkit.getWorld()).getHandle(), EntitySpawnReason.LOAD);
        if (made == null) {
            throw new IllegalStateException("Minecraft makes no entity of the type " + key);
        }
        BukkitMembers.link(made, bukkit);
        follow(made, bukkit);
        return made;
    }

    // An entity a plugin removes leaves the world.
    private static void follow(Entity entity, CraftEntity bukkit) {
        entity.setLevelCallback(new EntityInLevelCallback() {
            @Override
            public void onMove() {
                // A copy that moves stays a copy.
            }

            @Override
            public void onRemove(Entity.RemovalReason reason) {
                if (reason.shouldDestroy()) {
                    ServerThread.execute(bukkit::remove);
                }
            }
        });
    }

    /** Returns the Bukkit entity of a Minecraft one. */
    public static CraftEntity bukkit(Entity entity) {
        if (entity instanceof ServerPlayer player) {
            return player.getBukkitEntity();
        }
        CraftEntity known = BukkitMembers.linked(entity);
        return known != null ? known : wrap(entity);
    }

    private static CraftEntity wrap(Entity entity) {
        if (!(entity.level() instanceof WorldLevel level)) {
            throw new IllegalStateException("The entity has no world of this server");
        }
        CompoundTag tag = saved(entity);
        tag.putString("id", BuiltInRegistries.ENTITY_TYPE.getKey(entity.getType()).toString());
        Map<String, Object> saved = Nbt.decodeCompound(Tags.write(tag));
        if (!(Unspawned.make(level.getWorld(), saved) instanceof CraftEntity made)) {
            throw new IllegalStateException("Cannot make an entity of the type " + tag.getStringOr("id", ""));
        }
        link(entity, made);
        return made;
    }

    // Joins an entity and its riders with their Bukkit entities.
    private static void link(Entity entity, CraftEntity made) {
        BukkitMembers.link(entity, made);
        made.adopt(entity);
        entity.setId(made.getEntityId());
        List<Entity> riders = entity.getPassengers();
        List<org.bukkit.entity.Entity> seats = made.getPassengers();
        for (int i = 0; i < riders.size() && i < seats.size(); i++) {
            if (seats.get(i) instanceof CraftEntity rider) {
                link(riders.get(i), rider);
            }
        }
    }

    /** Adds an entity a plugin made and its riders to its world. */
    public static boolean add(ServerLevel level, Entity entity, SpawnReason reason) {
        if (!(level instanceof WorldLevel) || entity instanceof ServerPlayer) {
            return false;
        }
        CraftEntity made = bukkit(entity);
        if (!Unspawned.waits(made)) {
            return false;
        }
        nameShooters(entity);
        Unspawned.join(made, reason);
        boolean joined = !Unspawned.waits(made) && made.isValid();
        if (joined) {
            joined(entity);
        }
        return joined;
    }

    /** Names the shooters of an entity and its riders before they join. */
    static void nameShooters(Entity entity) {
        entity.getSelfAndPassengers().forEach(each -> {
            if (each instanceof Projectile projectile && projectile.getOwner() instanceof Entity owner
                    && BukkitMembers.linked(each) instanceof org.bukkit.entity.Projectile thrown
                    && bukkit(owner) instanceof ProjectileSource source) {
                thrown.setShooter(source);
            }
        });
    }

    // The riders joined with the entity.
    private static void joined(Entity entity) {
        CraftEntity made = BukkitMembers.linked(entity);
        if (made != null) {
            follow(entity, made);
            OwnEntities.add(entity, made);
        }
        entity.getPassengers().forEach(LiveEntity::joined);
    }

    /** Adds an entity and its riders without an answer. */
    public static void addAll(ServerLevel level, Entity entity, SpawnReason reason) {
        add(level, entity, reason);
    }

    /** Damages an entity of the server. Returns whether it got hurt or a negative number for other entities. */
    public static int hurt(Entity entity, DamageSource source, float amount) {
        CraftEntity known = entity instanceof LivePlayer player ? player.getBukkitEntity()
                : BukkitMembers.linked(entity);
        if (!(known instanceof LivingEntity bukkit) || Unspawned.waits(known)) {
            return -1;
        }
        OwnEntities.Own own = OwnEntities.of(entity);
        double before = bukkit.getHealth() + bukkit.getAbsorptionAmount();
        if (own != null && own.writes(OwnMethod.HURT)) {
            if (OwnCalls.spared(own, source)) {
                return 0;
            }
            EntityApis.damage(known, amount, HitSources.bukkit(source, known.getWorld()));
        } else {
            bukkit.damage(amount, HitSources.bukkit(source, known.getWorld()));
        }
        return bukkit.isDead() || bukkit.getHealth() + bukkit.getAbsorptionAmount() < before ? 1 : 0;
    }
}

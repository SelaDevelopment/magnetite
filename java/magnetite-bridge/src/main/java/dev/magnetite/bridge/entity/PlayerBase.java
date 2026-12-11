package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.base.AbstractPlayer;
import dev.magnetite.bridge.inventory.ItemCodec;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Predicate;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.key.Namespaced;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.serializer.gson.GsonComponentSerializer;
import net.kyori.adventure.text.serializer.legacy.LegacyComponentSerializer;
import net.kyori.adventure.util.TriState;
import org.bukkit.Bukkit;
import org.bukkit.Chunk;
import org.bukkit.EntityEffect;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Sound;
import org.bukkit.SoundCategory;
import org.bukkit.World;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeInstance;
import org.bukkit.block.PistonMoveReaction;
import org.bukkit.damage.DamageSource;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityCategory;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.bukkit.entity.Pose;
import org.bukkit.entity.SpawnCategory;
import org.bukkit.event.entity.CreatureSpawnEvent;
import org.bukkit.event.entity.EntityDamageEvent;
import org.bukkit.event.entity.EntityRegainHealthEvent;
import org.bukkit.event.entity.EntityRemoveEvent;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.bukkit.util.BoundingBox;
import org.jspecify.annotations.Nullable;

/** The entity side of a player in the Rust player entity, through its host call. */
@SuppressWarnings({"deprecation", "removal"})
public abstract class PlayerBase extends AbstractPlayer {

    // Vanilla values a version 2 table without the host call shows.
    private static final long[] DEFAULTS = defaults();
    // Damage types in the bypasses_invulnerability tag of the vanilla data.
    private static final Set<String> BYPASSES_INVULNERABILITY = Set.of("minecraft:out_of_world",
            "minecraft:generic_kill");

    private volatile long @Nullable [] lastRecord;
    private volatile @Nullable EntityDamageEvent lastDamageCause;
    private volatile @Nullable Location origin;
    private volatile boolean persistent = true;
    private volatile boolean noPhysics;
    private volatile boolean fixedPose;
    private volatile boolean visibleByDefault = true;
    private volatile float hurtDirection;
    private volatile int noActionTicks;
    private volatile TriState friction = TriState.NOT_SET;
    private volatile double lastScale = 20;
    private final Map<Key, Predicate<Entity>> alliedRules = new ConcurrentHashMap<>();
    private final Set<UUID> collidableExemptions = ConcurrentHashMap.newKeySet();

    /** Creates the base. */
    protected PlayerBase() {
    }

    /** Returns the Rust entity id. */
    public abstract int id();

    private static long[] defaults() {
        long[] d = new long[PlayerHost.LEN];
        d[PlayerHost.AIR] = 300;
        d[PlayerHost.MAX_AIR] = 300;
        d[PlayerHost.MAX_NO_DAMAGE] = 20;
        d[PlayerHost.FLAGS] = PlayerHost.CAN_PICKUP | PlayerHost.COLLIDABLE | PlayerHost.AFFECTS_SPAWNING;
        d[PlayerHost.VISUAL_FIRE] = -1;
        d[PlayerHost.KILLER] = -1;
        d[PlayerHost.ATTACK_DELAY] = PlayerHost.bits(5);
        d[PlayerHost.USE_HAND] = -1;
        d[PlayerHost.REGEN_SATURATED] = 10;
        d[PlayerHost.REGEN_UNSATURATED] = 80;
        d[PlayerHost.STARVATION] = 80;
        d[PlayerHost.FLYING_FALL] = -1;
        d[PlayerHost.CAMERA] = -1;
        d[PlayerHost.HEALTH_SCALE] = PlayerHost.bits(Double.NaN);
        d[PlayerHost.VIEW_DISTANCE] = 10;
        d[PlayerHost.SIM_DISTANCE] = 10;
        d[PlayerHost.VEHICLE] = -1;
        return d;
    }

    /** Reads the entity record, the last one when it cannot be read now. */
    protected final long[] record() {
        long[] r = isOnline() ? PlayerHost.read(id()) : null;
        if (r != null) {
            lastRecord = r;
            return r;
        }
        long[] last = lastRecord;
        return last != null ? last : DEFAULTS;
    }

    private long field(int f) {
        return record()[f];
    }

    private int intField(int f) {
        return (int) field(f);
    }

    private boolean has(long bit) {
        return (field(PlayerHost.FLAGS) & bit) != 0;
    }

    private void write(int f, long v) {
        if (isOnline()) {
            PlayerHost.write(id(), f, v);
        }
    }

    private void flag(long bit, boolean on) {
        if (isOnline()) {
            PlayerHost.flag(id(), bit, on);
        }
    }

    private void act(int kind, long... args) {
        if (isOnline()) {
            PlayerHost.action(id(), kind, new byte[0], args);
        }
    }

    /** Wraps any entity by id, players first, or null when nothing has the id. */
    static @Nullable Entity entity(long id) {
        if (id < 0) {
            return null;
        }
        for (Player p : Bukkit.getOnlinePlayers()) {
            if (p.getEntityId() == id) {
                return p;
            }
        }
        return MagnetiteMob.byId((int) id);
    }

    /** Records where the player first entered the world, for getOrigin. */
    protected final void markOrigin(Location at) {
        if (origin == null) {
            origin = at.clone();
        }
    }

    // Fire and freezing

    @Override
    public int getFireTicks() {
        return intField(PlayerHost.FIRE);
    }

    @Override
    public void setFireTicks(int ticks) {
        write(PlayerHost.FIRE, ticks);
    }

    @Override
    public int getMaxFireTicks() {
        // Player getFireImmuneTicks.
        return 20;
    }

    @Override
    public boolean isVisualFire() {
        return field(PlayerHost.VISUAL_FIRE) == 1;
    }

    @Override
    public TriState getVisualFire() {
        long v = field(PlayerHost.VISUAL_FIRE);
        return v < 0 ? TriState.NOT_SET : TriState.byBoolean(v == 1);
    }

    @Override
    public void setVisualFire(boolean fire) {
        setVisualFire(TriState.byBoolean(fire));
    }

    @Override
    public void setVisualFire(TriState fire) {
        write(PlayerHost.VISUAL_FIRE, fire == TriState.NOT_SET ? -1 : fire == TriState.TRUE ? 1 : 0);
    }

    @Override
    public int getFreezeTicks() {
        return intField(PlayerHost.FREEZE);
    }

    @Override
    public void setFreezeTicks(int ticks) {
        if (ticks < 0) {
            throw new IllegalArgumentException("Ticks (" + ticks + ") cannot be less than 0");
        }
        write(PlayerHost.FREEZE, ticks);
    }

    @Override
    public int getMaxFreezeTicks() {
        // Entity getTicksRequiredToFreeze.
        return 140;
    }

    @Override
    public boolean isFrozen() {
        return getFreezeTicks() >= getMaxFreezeTicks();
    }

    @Override
    public void lockFreezeTicks(boolean locked) {
        flag(PlayerHost.FREEZE_LOCKED, locked);
    }

    @Override
    public boolean isFreezeTickingLocked() {
        return has(PlayerHost.FREEZE_LOCKED);
    }

    @Override
    public boolean isInPowderedSnow() {
        return has(PlayerHost.IN_POWDER_SNOW);
    }

    // Air and immunity

    @Override
    public int getRemainingAir() {
        return intField(PlayerHost.AIR);
    }

    @Override
    public void setRemainingAir(int ticks) {
        write(PlayerHost.AIR, ticks);
    }

    @Override
    public int getMaximumAir() {
        return intField(PlayerHost.MAX_AIR);
    }

    @Override
    public void setMaximumAir(int ticks) {
        write(PlayerHost.MAX_AIR, ticks);
    }

    @Override
    public int getNoDamageTicks() {
        return intField(PlayerHost.NO_DAMAGE);
    }

    @Override
    public void setNoDamageTicks(int ticks) {
        write(PlayerHost.NO_DAMAGE, ticks);
    }

    @Override
    public int getInvulnerableTime() {
        return getNoDamageTicks();
    }

    @Override
    public void setInvulnerableTime(int ticks) {
        setNoDamageTicks(ticks);
    }

    @Override
    public int getMaximumNoDamageTicks() {
        return intField(PlayerHost.MAX_NO_DAMAGE);
    }

    @Override
    public void setMaximumNoDamageTicks(int ticks) {
        write(PlayerHost.MAX_NO_DAMAGE, ticks);
    }

    @Override
    public double getLastDamage() {
        return PlayerHost.dbl(field(PlayerHost.LAST_DAMAGE));
    }

    @Override
    public void setLastDamage(double damage) {
        write(PlayerHost.LAST_DAMAGE, PlayerHost.bits(damage));
    }

    @Override
    public @Nullable EntityDamageEvent getLastDamageCause() {
        return lastDamageCause;
    }

    @Override
    public void setLastDamageCause(@Nullable EntityDamageEvent event) {
        lastDamageCause = event;
    }

    @Override
    public double getAbsorptionAmount() {
        return PlayerHost.dbl(field(PlayerHost.ABSORPTION));
    }

    @Override
    public void setAbsorptionAmount(double amount) {
        if (!(amount >= 0) || !Double.isFinite(amount)) {
            throw new IllegalArgumentException("amount < 0 or non finite");
        }
        write(PlayerHost.ABSORPTION, PlayerHost.bits(amount));
    }

    @Override
    public boolean isInvulnerable() {
        return has(PlayerHost.INVULNERABLE);
    }

    @Override
    public boolean isMarkedInvulnerable() {
        return has(PlayerHost.INVULNERABLE);
    }

    @Override
    public void setInvulnerable(boolean flag) {
        flag(PlayerHost.INVULNERABLE, flag);
    }

    @Override
    public boolean isInvulnerableTo(DamageSource source) {
        // Like Player isInvulnerableTo, the flag and the creative and spectator abilities.
        String type = source.getDamageType().getKey().toString();
        if (BYPASSES_INVULNERABILITY.contains(type)) {
            return false;
        }
        org.bukkit.GameMode mode = getGameMode();
        return isInvulnerable() || mode == org.bukkit.GameMode.CREATIVE || mode == org.bukkit.GameMode.SPECTATOR;
    }

    // Health

    @Override
    public void setMaxHealth(double health) {
        if (!(health > 0)) {
            throw new IllegalArgumentException("Max health amount (" + health + ") must be greater than 0");
        }
        AttributeInstance max = getAttribute(Attribute.MAX_HEALTH);
        if (max != null) {
            max.setBaseValue(health);
        }
        if (getHealth() > health) {
            setHealth(health);
        }
    }

    @Override
    public void resetMaxHealth() {
        AttributeInstance max = getAttribute(Attribute.MAX_HEALTH);
        if (max != null) {
            max.setBaseValue(max.getDefaultValue());
        }
    }

    @Override
    public void heal(double amount, EntityRegainHealthEvent.RegainReason reason) {
        if (!(amount > 0)) {
            throw new IllegalArgumentException("Amount must be greater than 0");
        }
        if (isOnline()) {
            PlayerHost.action(id(), PlayerHost.ACT_HEAL, reason.name().getBytes(StandardCharsets.UTF_8),
                    PlayerHost.bits(amount));
        }
    }

    @Override
    public void kill(DamageSource source) {
        damage(Float.MAX_VALUE, source);
    }

    @Override
    public void registerAttribute(Attribute attribute) {
        // Every player attribute is always there, like the vanilla player attribute map.
        if (getAttribute(attribute) == null) {
            throw new IllegalArgumentException("Players cannot hold " + attribute.getKey());
        }
    }

    @Override
    public @Nullable Player getKiller() {
        return entity(field(PlayerHost.KILLER)) instanceof Player p ? p : null;
    }

    @Override
    public void setKiller(@Nullable Player killer) {
        write(PlayerHost.KILLER, killer == null ? -1 : killer.getEntityId());
    }

    // Flags

    @Override
    public boolean isGlowing() {
        return has(PlayerHost.SHOWS_GLOWING);
    }

    @Override
    public void setGlowing(boolean flag) {
        flag(PlayerHost.GLOWING, flag);
    }

    @Override
    public boolean isInvisible() {
        return has(PlayerHost.SHOWS_INVISIBLE);
    }

    @Override
    public void setInvisible(boolean invisible) {
        flag(PlayerHost.INVISIBLE, invisible);
    }

    @Override
    public boolean isSilent() {
        return has(PlayerHost.SILENT);
    }

    @Override
    public void setSilent(boolean flag) {
        flag(PlayerHost.SILENT, flag);
    }

    @Override
    public boolean hasGravity() {
        return !has(PlayerHost.NO_GRAVITY);
    }

    @Override
    public void setGravity(boolean gravity) {
        flag(PlayerHost.NO_GRAVITY, !gravity);
    }

    @Override
    public double getDefaultGravity() {
        AttributeInstance gravity = getAttribute(Attribute.GRAVITY);
        return gravity != null ? gravity.getValue() : 0.08;
    }

    @Override
    public double getGravity() {
        return hasGravity() ? getDefaultGravity() : 0;
    }

    @Override
    public float getAirDrag() {
        // Entity getAirDrag, players keep the default.
        return 0.98F;
    }

    @Override
    public boolean isGliding() {
        return has(PlayerHost.GLIDING);
    }

    @Override
    public void setGliding(boolean gliding) {
        flag(PlayerHost.GLIDING, gliding);
    }

    @Override
    public boolean isSwimming() {
        return has(PlayerHost.SWIMMING);
    }

    @Override
    public void setSwimming(boolean swimming) {
        flag(PlayerHost.SWIMMING, swimming);
    }

    @Override
    public boolean isRiptiding() {
        return has(PlayerHost.RIPTIDE);
    }

    @Override
    public void setRiptiding(boolean riptiding) {
        flag(PlayerHost.RIPTIDE, riptiding);
    }

    @Override
    public void setSneaking(boolean sneak) {
        flag(PlayerHost.SNEAKING, sneak);
    }

    @Override
    public void setSprinting(boolean sprinting) {
        flag(PlayerHost.SPRINTING, sprinting);
    }

    @Override
    public boolean isInLava() {
        return has(PlayerHost.IN_LAVA);
    }

    @Override
    public boolean isInRain() {
        return has(PlayerHost.IN_RAIN);
    }

    @Override
    public boolean isUnderWater() {
        return has(PlayerHost.UNDER_WATER);
    }

    @Override
    public boolean isClimbing() {
        return has(PlayerHost.CLIMBING);
    }

    @Override
    public boolean isDead() {
        return !isOnline() || has(PlayerHost.DEAD);
    }

    @Override
    public boolean getCanPickupItems() {
        return has(PlayerHost.CAN_PICKUP);
    }

    @Override
    public void setCanPickupItems(boolean pickup) {
        flag(PlayerHost.CAN_PICKUP, pickup);
    }

    @Override
    public boolean isCollidable() {
        return has(PlayerHost.COLLIDABLE);
    }

    @Override
    public void setCollidable(boolean collidable) {
        flag(PlayerHost.COLLIDABLE, collidable);
    }

    @Override
    public Set<UUID> getCollidableExemptions() {
        return collidableExemptions;
    }

    @Override
    public boolean getAffectsSpawning() {
        return has(PlayerHost.AFFECTS_SPAWNING);
    }

    @Override
    public void setAffectsSpawning(boolean affects) {
        flag(PlayerHost.AFFECTS_SPAWNING, affects);
    }

    @Override
    public boolean isPersistent() {
        return persistent;
    }

    @Override
    public void setPersistent(boolean persistent) {
        this.persistent = persistent;
    }

    @Override
    public boolean hasNoPhysics() {
        // Like Player tick, spectators move without physics and everyone else with.
        return noPhysics || getGameMode() == org.bukkit.GameMode.SPECTATOR;
    }

    @Override
    public void setNoPhysics(boolean noPhysics) {
        this.noPhysics = noPhysics;
    }

    @Override
    public TriState getFrictionState() {
        return friction;
    }

    @Override
    public void setFrictionState(TriState state) {
        friction = state;
    }

    // Names

    @Override
    public @Nullable String getCustomName() {
        Component name = customName();
        return name == null ? null : LegacyComponentSerializer.legacySection().serialize(name);
    }

    @Override
    public void setCustomName(@Nullable String name) {
        customName(name == null ? null : LegacyComponentSerializer.legacySection().deserialize(name));
    }

    @Override
    public @Nullable Component customName() {
        if (!isOnline()) {
            return null;
        }
        HostCall.Result r = PlayerHost.call(PlayerHost.request(id(), PlayerHost.NAME_GET));
        String json = r.ok() ? r.reader().text() : "";
        return json.isEmpty() ? null : GsonComponentSerializer.gson().deserialize(json);
    }

    @Override
    public void customName(@Nullable Component name) {
        if (isOnline()) {
            String json = name == null ? "" : GsonComponentSerializer.gson().serialize(name);
            PlayerHost.call(PlayerHost.request(id(), PlayerHost.NAME_SET).text(json));
        }
    }

    // Like Entity get, a player answers the custom name component and has no others.

    @Override
    @SuppressWarnings("unchecked")
    public <T> @Nullable T getData(io.papermc.paper.datacomponent.DataComponentType.Valued<T> type) {
        if (type.getKey().toString().equals("minecraft:custom_name")) {
            return (T) customName();
        }
        return null;
    }

    @Override
    public <T> @Nullable T getDataOrDefault(io.papermc.paper.datacomponent.DataComponentType.Valued<? extends T> type,
            @Nullable T fallback) {
        T value = getData(type);
        return value != null ? value : fallback;
    }

    @Override
    public boolean hasData(io.papermc.paper.datacomponent.DataComponentType type) {
        return type.getKey().toString().equals("minecraft:custom_name") && customName() != null;
    }

    @Override
    public boolean isCustomNameVisible() {
        return has(PlayerHost.NAME_VISIBLE);
    }

    @Override
    public void setCustomNameVisible(boolean flag) {
        flag(PlayerHost.NAME_VISIBLE, flag);
    }

    @Override
    public String getScoreboardEntryName() {
        return getName();
    }

    @Override
    public Component teamDisplayName() {
        // Like Player getDisplayName, the team of the main scoreboard decorates the name.
        Component name = Component.text(getName());
        org.bukkit.scoreboard.Team team = Bukkit.getScoreboardManager().getMainScoreboard().getEntryTeam(getName());
        if (team == null) {
            return name;
        }
        Component inner = team.hasColor() ? name.color(team.color()) : name;
        return Component.text().append(team.prefix()).append(inner).append(team.suffix()).build();
    }

    // Time lived, portals and the pose

    @Override
    public int getTicksLived() {
        return Math.max(1, intField(PlayerHost.TICKS_LIVED));
    }

    @Override
    public void setTicksLived(int value) {
        if (value <= 0) {
            throw new IllegalArgumentException("Age value (" + value + ") must be greater than 0");
        }
        write(PlayerHost.TICKS_LIVED, value);
    }

    @Override
    public int getPortalCooldown() {
        return intField(PlayerHost.PORTAL_COOLDOWN);
    }

    @Override
    public void setPortalCooldown(int cooldown) {
        if (cooldown < 0) {
            throw new IllegalArgumentException("Portal cooldown (" + cooldown + ") must be >= 0");
        }
        write(PlayerHost.PORTAL_COOLDOWN, cooldown);
    }

    @Override
    public Pose getPose() {
        if (isDead()) {
            return Pose.DYING;
        }
        Pose[] all = Pose.values();
        int id = intField(PlayerHost.POSE);
        Pose pose = id >= 0 && id < all.length ? all[id] : Pose.STANDING;
        if (pose != Pose.STANDING || fixedPose) {
            return pose;
        }
        if (isGliding()) {
            return Pose.FALL_FLYING;
        }
        if (isSwimming()) {
            return Pose.SWIMMING;
        }
        return isSneaking() ? Pose.SNEAKING : Pose.STANDING;
    }

    @Override
    public void setPose(Pose pose, boolean fixed) {
        write(PlayerHost.POSE, pose.ordinal());
        fixedPose = fixed;
    }

    @Override
    public boolean hasFixedPose() {
        return fixedPose;
    }

    @Override
    public void unsetFixedPose() {
        fixedPose = false;
    }

    @Override
    public void setRotation(io.papermc.paper.math.Angle yaw, io.papermc.paper.math.Angle pitch) {
        Location at = getLocation();
        float y = yaw.relative() ? at.getYaw() + yaw.degrees() : yaw.degrees();
        float p = pitch.relative() ? at.getPitch() + pitch.degrees() : pitch.degrees();
        setRotation(y, p);
    }

    @Override
    public float getBodyYaw() {
        return (float) PlayerHost.dbl(field(PlayerHost.BODY_YAW));
    }

    @Override
    public void setBodyYaw(float bodyYaw) {
        write(PlayerHost.BODY_YAW, PlayerHost.bits(bodyYaw));
    }

    @Override
    public float getFallDistance() {
        return (float) PlayerHost.dbl(field(PlayerHost.FALL_DISTANCE));
    }

    @Override
    public void setFallDistance(float distance) {
        write(PlayerHost.FALL_DISTANCE, PlayerHost.bits(distance));
    }

    @Override
    public float getHurtDirection() {
        return hurtDirection;
    }

    @Override
    public void setHurtDirection(float hurtDirection) {
        this.hurtDirection = hurtDirection;
    }

    @Override
    public int getNoActionTicks() {
        return noActionTicks;
    }

    @Override
    public void setNoActionTicks(int ticks) {
        noActionTicks = ticks;
    }

    // Arrows and stingers

    @Override
    public int getArrowsInBody() {
        return intField(PlayerHost.ARROWS);
    }

    @Override
    public void setArrowsInBody(int count, boolean fireEvent) {
        if (count < 0) {
            throw new IllegalArgumentException("New arrow amount must be >= 0");
        }
        write(PlayerHost.ARROWS, count);
    }

    @Override
    public int getArrowCooldown() {
        return intField(PlayerHost.ARROW_TIMER);
    }

    @Override
    public void setArrowCooldown(int ticks) {
        write(PlayerHost.ARROW_TIMER, ticks);
    }

    @Override
    public int getBeeStingersInBody() {
        return intField(PlayerHost.STINGERS);
    }

    @Override
    public void setBeeStingersInBody(int count) {
        if (count < 0) {
            throw new IllegalArgumentException("New bee stinger amount must be >= 0");
        }
        write(PlayerHost.STINGERS, count);
    }

    @Override
    public int getBeeStingerCooldown() {
        return intField(PlayerHost.STINGER_TIMER);
    }

    @Override
    public void setBeeStingerCooldown(int ticks) {
        write(PlayerHost.STINGER_TIMER, ticks);
    }

    // Riding

    @Override
    public @Nullable Entity getVehicle() {
        return entity(field(PlayerHost.VEHICLE));
    }

    @Override
    public boolean isInsideVehicle() {
        return field(PlayerHost.VEHICLE) >= 0;
    }

    @Override
    public boolean leaveVehicle() {
        if (!isInsideVehicle()) {
            return false;
        }
        act(PlayerHost.ACT_DISMOUNT, id());
        return true;
    }

    @Override
    public List<Entity> getPassengers() {
        List<Entity> out = new ArrayList<>();
        if (!isOnline()) {
            return out;
        }
        for (long p : PlayerHost.list(id(), PlayerHost.PASSENGERS)) {
            Entity e = entity(p);
            if (e != null) {
                out.add(e);
            }
        }
        return out;
    }

    @Override
    public boolean isEmpty() {
        return getPassengers().isEmpty();
    }

    @Override
    public @Nullable Entity getPassenger() {
        List<Entity> all = getPassengers();
        return all.isEmpty() ? null : all.get(0);
    }

    @Override
    public boolean setPassenger(Entity passenger) {
        if (passenger == this) {
            throw new IllegalArgumentException("Entity cannot ride itself.");
        }
        eject();
        return addPassenger(passenger);
    }

    @Override
    public boolean addPassenger(Entity passenger) {
        if (passenger == this || passenger.getEntityId() == id()) {
            throw new IllegalArgumentException("Entity cannot ride itself.");
        }
        if (getPassengers().contains(passenger)) {
            return false;
        }
        act(PlayerHost.ACT_MOUNT, passenger.getEntityId(), id());
        return true;
    }

    @Override
    public boolean removePassenger(Entity passenger) {
        for (Entity p : getPassengers()) {
            if (p.getEntityId() == passenger.getEntityId()) {
                act(PlayerHost.ACT_DISMOUNT, p.getEntityId());
                return true;
            }
        }
        return false;
    }

    @Override
    public boolean eject() {
        List<Entity> all = getPassengers();
        for (Entity p : all) {
            act(PlayerHost.ACT_DISMOUNT, p.getEntityId());
        }
        return !all.isEmpty();
    }

    // Tracking and visibility

    @Override
    public Set<Player> getTrackedBy() {
        Set<Player> out = new LinkedHashSet<>();
        if (!isOnline()) {
            return out;
        }
        for (long v : PlayerHost.list(id(), PlayerHost.TRACKERS)) {
            if (entity(v) instanceof Player p) {
                out.add(p);
            }
        }
        return out;
    }

    @Override
    public Set<Player> getTrackedPlayers() {
        return getTrackedBy();
    }

    @Override
    public boolean isTrackedBy(Player player) {
        return getTrackedBy().contains(player);
    }

    @Override
    public boolean isVisibleByDefault() {
        return visibleByDefault;
    }

    @Override
    public void setVisibleByDefault(boolean visible) {
        if (visibleByDefault == visible) {
            return;
        }
        visibleByDefault = visible;
        // Like Paper, everyone who has no plugin rule for this player follows the default.
        for (Player other : Bukkit.getOnlinePlayers()) {
            if (other != this) {
                if (visible) {
                    other.showPlayer((Player) this);
                } else {
                    other.hidePlayer((Player) this);
                }
            }
        }
    }

    @Override
    public void playEffect(EntityEffect effect) {
        if (!effect.isApplicableTo(this)) {
            throw new IllegalArgumentException(effect + " is not applicable to this entity");
        }
        act(PlayerHost.ACT_ENTITY_EVENT, effect.getData());
    }

    @Override
    public void broadcastHurtAnimation(Collection<Player> players) {
        for (Player p : players) {
            if (p instanceof PlayerBase base && base.isOnline()) {
                PlayerHost.client(base.id(), PlayerHost.C_HURT,
                        new Wire.Writer().i32(id()).i64(PlayerHost.bits(getHurtDirection())));
            }
        }
    }

    // Allies

    @Override
    public Map<Key, Predicate<Entity>> getAdditionalAlliedRules() {
        return Collections.unmodifiableMap(new LinkedHashMap<>(alliedRules));
    }

    @Override
    public void addAdditionalAlliedRule(Key key, Predicate<Entity> rule) {
        alliedRules.put(key, rule);
    }

    @Override
    public void removeAdditionalAlliedRule(Key key) {
        alliedRules.remove(key);
    }

    @Override
    public void removeAdditionalAlliedRule(Namespaced key) {
        alliedRules.keySet().removeIf(k -> k.namespace().equals(key.namespace()));
    }

    @Override
    public boolean isAlliedTo(Entity other) {
        for (Predicate<Entity> rule : alliedRules.values()) {
            if (rule.test(other)) {
                return true;
            }
        }
        // Like Entity isAlliedTo, teammates on the main scoreboard are allies.
        org.bukkit.scoreboard.Scoreboard board = Bukkit.getScoreboardManager().getMainScoreboard();
        String otherEntry = other instanceof Player p ? p.getName() : other.getUniqueId().toString();
        org.bukkit.scoreboard.Team mine = board.getEntryTeam(getName());
        org.bukkit.scoreboard.Team theirs = board.getEntryTeam(otherEntry);
        return mine != null && theirs != null && mine.getName().equals(theirs.getName());
    }

    // Sounds

    @Override
    public SoundCategory getSoundCategory() {
        return SoundCategory.PLAYERS;
    }

    @Override
    public net.kyori.adventure.sound.Sound.Source soundSource() {
        return net.kyori.adventure.sound.Sound.Source.PLAYER;
    }

    @Override
    public Sound getSwimSound() {
        return Sound.ENTITY_PLAYER_SWIM;
    }

    @Override
    public Sound getSwimSplashSound() {
        return Sound.ENTITY_PLAYER_SPLASH;
    }

    @Override
    public Sound getSwimHighSpeedSplashSound() {
        return Sound.ENTITY_PLAYER_SPLASH_HIGH_SPEED;
    }

    @Override
    public Sound getDeathSound() {
        return Sound.ENTITY_PLAYER_DEATH;
    }

    @Override
    public Sound getHurtSound() {
        return Sound.ENTITY_PLAYER_HURT;
    }

    @Override
    public Sound getHurtSound(DamageSource source) {
        // Like Player getHurtSound, the damage effects of the type pick the sound.
        return source.getDamageType().getDamageEffect().getSound();
    }

    @Override
    public Sound getFallDamageSound(int fallHeight) {
        return fallHeight > 4 ? getFallDamageSoundBig() : getFallDamageSoundSmall();
    }

    @Override
    public Sound getFallDamageSoundSmall() {
        return Sound.ENTITY_PLAYER_SMALL_FALL;
    }

    @Override
    public Sound getFallDamageSoundBig() {
        return Sound.ENTITY_PLAYER_BIG_FALL;
    }

    @Override
    public Sound getDrinkingSound(ItemStack itemStack) {
        return Sound.ENTITY_GENERIC_DRINK;
    }

    @Override
    public Sound getEatingSound(ItemStack itemStack) {
        return Sound.ENTITY_GENERIC_EAT;
    }

    @Override
    public float getSoundVolume() {
        return 1.0F;
    }

    @Override
    public float getSoundPitch() {
        // Player getVoicePitch.
        return 1.0F;
    }

    // Spawning facts

    @Override
    public SpawnCategory getSpawnCategory() {
        return SpawnCategory.MISC;
    }

    @Override
    public EntityCategory getCategory() {
        return EntityCategory.NONE;
    }

    @Override
    public CreatureSpawnEvent.SpawnReason getEntitySpawnReason() {
        return CreatureSpawnEvent.SpawnReason.DEFAULT;
    }

    @Override
    public boolean fromMobSpawner() {
        return false;
    }

    @Override
    public @Nullable Location getOrigin() {
        Location at = origin;
        return at == null ? null : at.clone();
    }

    @Override
    public io.papermc.paper.entity.@Nullable RemovalReason getRemovalReason() {
        return isOnline() ? null : io.papermc.paper.entity.RemovalReason.UNLOADED_WITH_PLAYER;
    }

    @Override
    public EntityRemoveEvent.@Nullable Cause getRemoveEventCause() {
        return isOnline() ? null : EntityRemoveEvent.Cause.PLAYER_QUIT;
    }

    @Override
    public void remove() {
        throw new UnsupportedOperationException("Cannot remove player " + getName() + ", use kickPlayer instead");
    }

    @Override
    public Entity copy() {
        throw new IllegalArgumentException("Cannot copy a player");
    }

    @Override
    public Entity copy(Location to) {
        throw new IllegalArgumentException("Cannot copy a player");
    }

    @Override
    public org.bukkit.entity.@Nullable EntitySnapshot createSnapshot() {
        // Players are never saved as entity data, like EntityType canSerialize.
        return null;
    }

    @Override
    public boolean spawnAt(Location location, CreatureSpawnEvent.SpawnReason reason) {
        throw new UnsupportedOperationException("Players are spawned by joining, not by spawnAt");
    }

    @Override
    public @Nullable String getAsString() {
        return null;
    }

    @Override
    public ItemStack getPickItemStack() {
        return ItemStack.empty();
    }

    @Override
    public PistonMoveReaction getPistonMoveReaction() {
        return PistonMoveReaction.MOVE;
    }

    @Override
    public ItemStack getWeapon() {
        return getInventory().getItemInMainHand();
    }

    @Override
    public boolean collidesAt(Location location) {
        BoundingBox box = getBoundingBox();
        Location at = getLocation();
        return wouldCollideUsing(box.shift(location.getX() - at.getX(), location.getY() - at.getY(),
                location.getZ() - at.getZ()));
    }

    @Override
    public boolean wouldCollideUsing(BoundingBox box) {
        return getWorld().hasCollisionsIn(box);
    }

    // Item use

    private @Nullable EquipmentSlot usingSlot() {
        long hand = field(PlayerHost.USE_HAND);
        return hand < 0 ? null : hand == 0 ? EquipmentSlot.HAND : EquipmentSlot.OFF_HAND;
    }

    @Override
    public boolean hasActiveItem() {
        return usingSlot() != null;
    }

    @Override
    public boolean isHandRaised() {
        return hasActiveItem();
    }

    @Override
    public EquipmentSlot getActiveItemHand() {
        EquipmentSlot slot = usingSlot();
        return slot == null ? EquipmentSlot.HAND : slot;
    }

    @Override
    public ItemStack getActiveItem() {
        EquipmentSlot slot = usingSlot();
        return slot == null ? ItemStack.empty() : getInventory().getItem(slot);
    }

    @Override
    public @Nullable ItemStack getItemInUse() {
        ItemStack item = getActiveItem();
        return item.isEmpty() ? null : item;
    }

    @Override
    public int getActiveItemRemainingTime() {
        return hasActiveItem() ? intField(PlayerHost.USE_LEFT) : 0;
    }

    @Override
    public void setActiveItemRemainingTime(int ticks) {
        if (ticks < 0) {
            throw new IllegalArgumentException("ticks must be >= 0");
        }
        write(PlayerHost.USE_LEFT, ticks);
    }

    @Override
    public int getActiveItemUsedTime() {
        return hasActiveItem() ? intField(PlayerHost.USE_TICKS) : 0;
    }

    @Override
    public int getItemInUseTicks() {
        return getActiveItemRemainingTime();
    }

    @Override
    public void setItemInUseTicks(int ticks) {
        write(PlayerHost.USE_LEFT, Math.max(0, ticks));
    }

    @Override
    public void startUsingItem(EquipmentSlot hand) {
        if (hand != EquipmentSlot.HAND && hand != EquipmentSlot.OFF_HAND) {
            throw new IllegalArgumentException("hand may only be HAND or OFF_HAND");
        }
        act(PlayerHost.ACT_USE_START, hand == EquipmentSlot.HAND ? 0 : 1);
    }

    @Override
    public void clearActiveItem() {
        act(PlayerHost.ACT_USE_STOP);
    }

    @Override
    public void completeUsingActiveItem() {
        act(PlayerHost.ACT_USE_COMPLETE);
    }

    @Override
    public boolean canUseEquipmentSlot(EquipmentSlot slot) {
        // LivingEntity canUseSlot for a player, no body armor and no saddle.
        return slot != EquipmentSlot.BODY && slot != EquipmentSlot.SADDLE;
    }

    @Override
    public boolean canBreatheUnderwater() {
        return false;
    }

    // Swings, attacks and animations

    @Override
    public void swingMainHand() {
        act(PlayerHost.ACT_SWING, 0);
    }

    @Override
    public void swingOffHand() {
        act(PlayerHost.ACT_SWING, 1);
    }

    @Override
    public void swingHand(EquipmentSlot hand, io.papermc.paper.datacomponent.item.SwingAnimation animation) {
        if (hand != EquipmentSlot.HAND && hand != EquipmentSlot.OFF_HAND) {
            throw new IllegalArgumentException("Expected a hand slot, got " + hand);
        }
        act(PlayerHost.ACT_SWING, hand == EquipmentSlot.HAND ? 0 : 1);
    }

    @Override
    public void attack(Entity target) {
        if (target == this) {
            throw new IllegalArgumentException("Cannot attack self");
        }
        act(PlayerHost.ACT_ATTACK, target.getEntityId());
    }

    @Override
    public void knockback(double strength, double directionX, double directionZ) {
        if (strength <= 0) {
            throw new IllegalArgumentException("Knockback strength must be > 0");
        }
        act(PlayerHost.ACT_KNOCKBACK, PlayerHost.bits(strength), PlayerHost.bits(directionX),
                PlayerHost.bits(directionZ));
    }

    @Override
    public void playHurtAnimation(float yaw) {
        // Like Paper, the yaw is relative to the entity, the packet wants it absolute.
        act(PlayerHost.ACT_HURT_ANIMATION, PlayerHost.bits(yaw));
    }

    @Override
    public void playPickupItemAnimation(org.bukkit.entity.Item item, int quantity) {
        act(PlayerHost.ACT_PICKUP_ANIMATION, item.getEntityId(), quantity);
    }

    private static int slotIndex(EquipmentSlot slot) {
        return switch (slot) {
            case HAND -> 0;
            case OFF_HAND -> 1;
            case FEET -> 2;
            case LEGS -> 3;
            case CHEST -> 4;
            case HEAD -> 5;
            default -> 6;
        };
    }

    @Override
    public void broadcastSlotBreak(EquipmentSlot slot) {
        act(PlayerHost.ACT_SLOT_BREAK, slotIndex(slot), 0);
    }

    @Override
    public void broadcastSlotBreak(EquipmentSlot slot, Collection<Player> players) {
        long[] args = new long[players.size() + 2];
        args[0] = slotIndex(slot);
        args[1] = 1;
        int i = 2;
        for (Player p : players) {
            args[i++] = p.getEntityId();
        }
        act(PlayerHost.ACT_SLOT_BREAK, args);
    }

    @Override
    public void damageItemStack(EquipmentSlot slot, int amount) {
        act(PlayerHost.ACT_DAMAGE_ITEM, slotIndex(slot), amount);
    }

    @Override
    public void startRiptideAttack(int duration, float attackStrength, @Nullable ItemStack attackItem) {
        if (duration <= 0) {
            throw new IllegalArgumentException("Duration must be greater than 0");
        }
        if (isOnline()) {
            PlayerHost.action(id(), PlayerHost.ACT_RIPTIDE, ItemCodec.encode(attackItem), duration,
                    PlayerHost.bits(attackStrength));
        }
    }

    // Attack strength

    /** Ticks a full swing takes, like getCurrentItemAttackStrengthDelay. */
    public float getCooldownPeriod() {
        return (float) PlayerHost.dbl(field(PlayerHost.ATTACK_DELAY));
    }

    /** The attack strength scale after some more ticks, like getAttackStrengthScale. */
    public float getCooledAttackStrength(float adjustTicks) {
        long[] r = record();
        float delay = (float) PlayerHost.dbl(r[PlayerHost.ATTACK_DELAY]);
        float v = (r[PlayerHost.ATTACK_TICKER] + adjustTicks) / delay;
        return Math.max(0, Math.min(1, v));
    }

    /** Starts the swing over, like resetAttackStrengthTicker. */
    public void resetCooldown() {
        write(PlayerHost.ATTACK_TICKER, 0);
    }

    @Override
    public float getAttackCooldown() {
        return getCooledAttackStrength(0.5F);
    }

    @Override
    public boolean canCriticalAttack(Entity target) {
        // Like Player canCriticalAttack.
        return getFallDistance() > 0 && !isOnGround() && !isClimbing() && !isInWater()
                && !hasPotionEffect(org.bukkit.potion.PotionEffectType.BLINDNESS) && !isInsideVehicle()
                && target instanceof LivingEntity && !isSprinting();
    }

    // Cooldowns

    private static String group(ItemStack item) {
        return item.getType().getKey().toString();
    }

    private int cooldown(String group) {
        if (!isOnline()) {
            return 0;
        }
        HostCall.Result r = PlayerHost.call(PlayerHost.request(id(), PlayerHost.COOLDOWN_GET).text(group));
        return r.ok() ? r.reader().i32() : 0;
    }

    private void cooldown(String group, int ticks) {
        if (ticks < 0) {
            throw new IllegalArgumentException("Cannot have negative cooldown");
        }
        if (isOnline()) {
            PlayerHost.call(PlayerHost.request(id(), PlayerHost.COOLDOWN_SET).text(group).i32(ticks));
        }
    }

    @Override
    public int getCooldown(Material material) {
        return cooldown(material.getKey().toString());
    }

    @Override
    public boolean hasCooldown(Material material) {
        return getCooldown(material) > 0;
    }

    @Override
    public int getCooldown(ItemStack item) {
        return cooldown(group(item));
    }

    @Override
    public boolean hasCooldown(ItemStack item) {
        return getCooldown(item) > 0;
    }

    @Override
    public void setCooldown(ItemStack item, int ticks) {
        cooldown(group(item), ticks);
    }

    @Override
    public int getCooldown(Key key) {
        return cooldown(key.asString());
    }

    @Override
    public void setCooldown(Key key, int ticks) {
        cooldown(key.asString(), ticks);
    }

    // Respawn, bed and death spots

    private @Nullable Location spot(int op) {
        if (!isOnline()) {
            return null;
        }
        HostCall.Result r = PlayerHost.call(PlayerHost.request(id(), op));
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        if (in.i32() == 0) {
            return null;
        }
        World w = Bukkit.getWorld(NamespacedKey.fromString(in.text()));
        int x = in.i32();
        int y = in.i32();
        int z = in.i32();
        if (w == null) {
            return null;
        }
        Location at = new Location(w, x, y, z);
        if (op == PlayerHost.RESPAWN_GET) {
            at.setYaw((float) PlayerHost.dbl(in.i64()));
        }
        return at;
    }

    /** Whether the respawn point was set by a command or plugin and holds without a bed. */
    protected final boolean respawnForced() {
        if (!isOnline()) {
            return false;
        }
        HostCall.Result r = PlayerHost.call(PlayerHost.request(id(), PlayerHost.RESPAWN_GET));
        if (!r.ok()) {
            return false;
        }
        Wire.Reader in = r.reader();
        if (in.i32() == 0) {
            return false;
        }
        in.text();
        in.i32();
        in.i32();
        in.i32();
        in.i64();
        return in.i32() != 0;
    }

    @Override
    public @Nullable Location getPotentialRespawnLocation() {
        return spot(PlayerHost.RESPAWN_GET);
    }

    @Override
    public @Nullable Location getRespawnLocation(boolean loadLocationAndValidate) {
        Location at = spot(PlayerHost.RESPAWN_GET);
        if (at == null || !loadLocationAndValidate || respawnForced()) {
            return at == null ? null : at.add(0.5, 0.1, 0.5);
        }
        // Like findRespawnPositionAndUseSpawnBlock, a bed or anchor must still be there.
        Material type = at.getBlock().getType();
        boolean valid = org.bukkit.Tag.BEDS.isTagged(type) || type == Material.RESPAWN_ANCHOR;
        return valid ? at.add(0.5, 0.5625, 0.5) : null;
    }

    @Override
    public void setRespawnLocation(@Nullable Location location, boolean force) {
        if (!isOnline()) {
            return;
        }
        Wire.Writer w = PlayerHost.request(id(), PlayerHost.RESPAWN_SET);
        if (location == null || location.getWorld() == null) {
            w.i32(0);
        } else {
            w.i32(1).text(location.getWorld().getKey().toString()).i32(location.getBlockX())
                    .i32(location.getBlockY()).i32(location.getBlockZ())
                    .i64(PlayerHost.bits(location.getYaw())).i32(force ? 1 : 0);
        }
        PlayerHost.call(w);
    }

    @Override
    public @Nullable Location getLastDeathLocation() {
        return spot(PlayerHost.DEATH_GET);
    }

    @Override
    public void setLastDeathLocation(@Nullable Location location) {
        if (!isOnline()) {
            return;
        }
        Wire.Writer w = PlayerHost.request(id(), PlayerHost.DEATH_SET);
        if (location == null || location.getWorld() == null) {
            w.i32(0);
        } else {
            w.i32(1).text(location.getWorld().getKey().toString()).i32(location.getBlockX())
                    .i32(location.getBlockY()).i32(location.getBlockZ());
        }
        PlayerHost.call(w);
    }

    @Override
    public Location getBedLocation() {
        if (!isSleeping()) {
            throw new IllegalStateException("Not sleeping");
        }
        Location at = getLocation();
        return new Location(at.getWorld(), at.getBlockX(), at.getBlockY(), at.getBlockZ());
    }

    @Override
    public int getSleepTicks() {
        return intField(PlayerHost.SLEEP_TICKS);
    }

    @Override
    public boolean isDeeplySleeping() {
        // Player isSleepingLongEnough.
        return isSleeping() && getSleepTicks() >= 100;
    }

    @Override
    public boolean sleep(Location location, boolean force) {
        if (location.getWorld() != getWorld()) {
            throw new IllegalArgumentException("Cannot sleep across worlds");
        }
        if (!org.bukkit.Tag.BEDS.isTagged(location.getBlock().getType())) {
            return false;
        }
        act(PlayerHost.ACT_SLEEP, location.getBlockX(), location.getBlockY(), location.getBlockZ());
        return true;
    }

    @Override
    public void wakeup(boolean setSpawnLocation) {
        if (!isSleeping()) {
            throw new IllegalStateException("Cannot wakeup if not sleeping");
        }
        act(PlayerHost.ACT_WAKE);
    }

    // Enchanting, score, experience and warden warnings

    @Override
    public int getEnchantmentSeed() {
        return intField(PlayerHost.ENCHANT_SEED);
    }

    @Override
    public void setEnchantmentSeed(int seed) {
        write(PlayerHost.ENCHANT_SEED, seed);
    }

    /** The score on the death screen. */
    public int getDeathScreenScore() {
        return intField(PlayerHost.SCORE);
    }

    /** Sets the score on the death screen. */
    public void setDeathScreenScore(int score) {
        write(PlayerHost.SCORE, score);
    }

    /** Ticks before experience orbs may be picked up again. */
    public int getExpCooldown() {
        return intField(PlayerHost.XP_COOLDOWN);
    }

    /** Sets the experience orb pickup cooldown. */
    public void setExpCooldown(int ticks) {
        // Like Paper, listeners hear the change with the plugin reason and may set another value.
        org.bukkit.event.player.PlayerExpCooldownChangeEvent event = new org.bukkit.event.player
                .PlayerExpCooldownChangeEvent((org.bukkit.entity.Player) this, ticks,
                        org.bukkit.event.player.PlayerExpCooldownChangeEvent.ChangeReason.PLUGIN);
        Bukkit.getPluginManager().callEvent(event);
        write(PlayerHost.XP_COOLDOWN, Math.max(0, event.getNewCooldown()));
    }

    /** The warden warning level from nought to four. */
    public int getWardenWarningLevel() {
        return intField(PlayerHost.WARDEN_LEVEL);
    }

    /** Sets the warden warning level. */
    public void setWardenWarningLevel(int warningLevel) {
        write(PlayerHost.WARDEN_LEVEL, warningLevel);
    }

    /** Ticks before the warning level may rise again. */
    public int getWardenWarningCooldown() {
        return intField(PlayerHost.WARDEN_COOLDOWN);
    }

    /** Sets the warden warning cooldown. */
    public void setWardenWarningCooldown(int cooldown) {
        write(PlayerHost.WARDEN_COOLDOWN, cooldown);
    }

    /** Ticks since the last warning. */
    public int getWardenTimeSinceLastWarning() {
        return intField(PlayerHost.WARDEN_SINCE);
    }

    /** Sets the ticks since the last warning. */
    public void setWardenTimeSinceLastWarning(int time) {
        write(PlayerHost.WARDEN_SINCE, time);
    }

    /** Raises the warning level like a sculk shrieker, unless the cooldown runs. */
    public void increaseWardenWarningLevel() {
        long[] r = record();
        if (r[PlayerHost.WARDEN_COOLDOWN] > 0) {
            return;
        }
        write(PlayerHost.WARDEN_SINCE, 0);
        write(PlayerHost.WARDEN_COOLDOWN, 200);
        write(PlayerHost.WARDEN_LEVEL, Math.min(4, r[PlayerHost.WARDEN_LEVEL] + 1));
    }

    // Regeneration

    @Override
    public int getSaturatedRegenRate() {
        return intField(PlayerHost.REGEN_SATURATED);
    }

    @Override
    public void setSaturatedRegenRate(int ticks) {
        write(PlayerHost.REGEN_SATURATED, ticks);
    }

    @Override
    public int getUnsaturatedRegenRate() {
        return intField(PlayerHost.REGEN_UNSATURATED);
    }

    @Override
    public void setUnsaturatedRegenRate(int ticks) {
        write(PlayerHost.REGEN_UNSATURATED, ticks);
    }

    @Override
    public int getStarvationRate() {
        return intField(PlayerHost.STARVATION);
    }

    @Override
    public void setStarvationRate(int ticks) {
        write(PlayerHost.STARVATION, ticks);
    }

    /** Whether a player that may fly still takes fall damage. */
    public TriState hasFlyingFallDamage() {
        long v = field(PlayerHost.FLYING_FALL);
        return v < 0 ? TriState.NOT_SET : TriState.byBoolean(v == 1);
    }

    /** Sets whether a player that may fly still takes fall damage. */
    public void setFlyingFallDamage(TriState flyingFallDamage) {
        write(PlayerHost.FLYING_FALL,
                flyingFallDamage == TriState.NOT_SET ? -1 : flyingFallDamage == TriState.TRUE ? 1 : 0);
    }

    // Camera, idle time, input and the tab list order

    /** The entity the spectator camera follows, null for the own eyes. */
    public @Nullable Entity getSpectatorTarget() {
        return entity(field(PlayerHost.CAMERA));
    }

    /** Makes a spectator look through another entity, null for the own eyes. */
    public void setSpectatorTarget(@Nullable Entity entity) {
        if (getGameMode() != org.bukkit.GameMode.SPECTATOR) {
            throw new IllegalArgumentException("Player must be in spectator mode");
        }
        write(PlayerHost.CAMERA, entity == null ? -1 : entity.getEntityId());
    }

    /** Time since the player last moved, turned or acted. */
    public Duration getIdleDuration() {
        return Duration.ofMillis(field(PlayerHost.IDLE_TICKS) * 50L);
    }

    /** Counts the player as active now. */
    public void resetIdleDuration() {
        write(PlayerHost.IDLE_TICKS, 0);
    }

    /** The keys of the last input packet. */
    public org.bukkit.Input getCurrentInput() {
        int keys = intField(PlayerHost.INPUT);
        return new KeyInput(keys);
    }

    private record KeyInput(int keys) implements org.bukkit.Input {
        @Override
        public boolean isForward() {
            return (keys & 1) != 0;
        }

        @Override
        public boolean isBackward() {
            return (keys & 2) != 0;
        }

        @Override
        public boolean isLeft() {
            return (keys & 4) != 0;
        }

        @Override
        public boolean isRight() {
            return (keys & 8) != 0;
        }

        @Override
        public boolean isJump() {
            return (keys & 16) != 0;
        }

        @Override
        public boolean isSneak() {
            return (keys & 32) != 0;
        }

        @Override
        public boolean isSprint() {
            return (keys & 64) != 0;
        }
    }

    @Override
    public boolean isJumping() {
        return (intField(PlayerHost.INPUT) & 16) != 0;
    }

    @Override
    public void setJumping(boolean jumping) {
        // The client drives the jump of its player, like the vanilla server player.
    }

    @Override
    public float getForwardsMovement() {
        int keys = intField(PlayerHost.INPUT);
        return ((keys & 1) != 0 ? 1 : 0) - ((keys & 2) != 0 ? 1 : 0);
    }

    @Override
    public float getSidewaysMovement() {
        int keys = intField(PlayerHost.INPUT);
        return ((keys & 4) != 0 ? 1 : 0) - ((keys & 8) != 0 ? 1 : 0);
    }

    @Override
    public float getUpwardsMovement() {
        return 0;
    }

    /** Position in the tab list, higher comes first. */
    public int getPlayerListOrder() {
        return intField(PlayerHost.LIST_ORDER);
    }

    /** Moves the player in the tab list of everyone. */
    public void setPlayerListOrder(int order) {
        if (order < 0) {
            throw new IllegalArgumentException("order cannot be negative");
        }
        write(PlayerHost.LIST_ORDER, order);
    }

    @Override
    public boolean isHealthScaled() {
        return !Double.isNaN(PlayerHost.dbl(field(PlayerHost.HEALTH_SCALE)));
    }

    @Override
    public double getHealthScale() {
        double scale = PlayerHost.dbl(field(PlayerHost.HEALTH_SCALE));
        return Double.isNaN(scale) ? lastScale : scale;
    }

    @Override
    public void setHealthScale(double scale) {
        if (!(scale > 0)) {
            throw new IllegalArgumentException("Must be greater than 0");
        }
        if (scale >= Float.MAX_VALUE) {
            throw new IllegalArgumentException("Must be less than " + Float.MAX_VALUE);
        }
        lastScale = scale;
        write(PlayerHost.HEALTH_SCALE, PlayerHost.bits(scale));
    }

    @Override
    public void setHealthScaled(boolean scale) {
        write(PlayerHost.HEALTH_SCALE, PlayerHost.bits(scale ? lastScale : Double.NaN));
    }

    /** Whether the credits were shown once. */
    public boolean hasSeenWinScreen() {
        return has(PlayerHost.SEEN_CREDITS);
    }

    /** Sets whether the credits were shown once. */
    public void setHasSeenWinScreen(boolean hasSeenWinScreen) {
        flag(PlayerHost.SEEN_CREDITS, hasSeenWinScreen);
    }

    // View and simulation distance, sent chunks

    @Override
    public void setViewDistance(int viewDistance) {
        if (viewDistance < 2 || viewDistance > 32) {
            throw new IllegalArgumentException("View distance " + viewDistance + " is out of range of [2, 32]");
        }
        write(PlayerHost.VIEW_DISTANCE, viewDistance);
    }

    @Override
    public int getSendViewDistance() {
        return intField(PlayerHost.VIEW_DISTANCE);
    }

    @Override
    public void setSendViewDistance(int viewDistance) {
        setViewDistance(viewDistance);
    }

    @Override
    public int getSimulationDistance() {
        return intField(PlayerHost.SIM_DISTANCE);
    }

    @Override
    public void setSimulationDistance(int simulationDistance) {
        if (simulationDistance < 2 || simulationDistance > 32) {
            throw new IllegalArgumentException("Simulation distance " + simulationDistance
                    + " is out of range of [2, 32]");
        }
        write(PlayerHost.SIM_DISTANCE, simulationDistance);
    }

    @Override
    public Set<Long> getSentChunkKeys() {
        Set<Long> out = new HashSet<>();
        if (isOnline()) {
            for (long key : PlayerHost.list(id(), PlayerHost.SENT_CHUNKS)) {
                out.add(key);
            }
        }
        return out;
    }

    @Override
    public Set<Chunk> getSentChunks() {
        Set<Chunk> out = new HashSet<>();
        World w = getWorld();
        for (long key : getSentChunkKeys()) {
            out.add(w.getChunkAt((int) key, (int) (key >> 32)));
        }
        return out;
    }

    @Override
    public boolean isChunkSent(long chunkKey) {
        return getSentChunkKeys().contains(chunkKey);
    }
}

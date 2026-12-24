package dev.magnetite.bridge.entity;

import static dev.magnetite.bridge.entity.MobState.bool;
import static dev.magnetite.bridge.entity.MobState.flag;
import static dev.magnetite.bridge.entity.MobState.integer;
import static dev.magnetite.bridge.entity.MobState.num;
import static dev.magnetite.bridge.entity.MobState.on;
import static dev.magnetite.bridge.entity.MobState.ordinal;
import static dev.magnetite.bridge.entity.MobState.place;
import static dev.magnetite.bridge.entity.MobState.put;
import static dev.magnetite.bridge.entity.MobState.text;
import static dev.magnetite.bridge.entity.SpeciesCommon.kind;

import com.destroystokyo.paper.entity.RangedEntity;
import com.destroystokyo.paper.event.entity.CreeperIgniteEvent;
import com.google.common.base.Preconditions;
import com.google.common.collect.ImmutableSet;
import dev.magnetite.bridge.inventory.MobInventories;
import dev.magnetite.bridge.world.LegacyData;
import dev.magnetite.bridge.world.StateBlockData;
import java.util.Arrays;
import java.util.Collections;
import java.util.EnumSet;
import java.util.Objects;
import java.util.Set;
import java.util.StringJoiner;
import java.util.UUID;
import org.bukkit.Bukkit;
import org.bukkit.DyeColor;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.OfflinePlayer;
import org.bukkit.Raid;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.block.data.BlockData;
import org.bukkit.boss.DragonBattle;
import org.bukkit.entity.AbstractCubeMob;
import org.bukkit.entity.AbstractSkeleton;
import org.bukkit.entity.ComplexEntityPart;
import org.bukkit.entity.ComplexLivingEntity;
import org.bukkit.entity.Creaking;
import org.bukkit.entity.Creeper;
import org.bukkit.entity.EnderDragon;
import org.bukkit.entity.Enderman;
import org.bukkit.entity.Endermite;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Evoker;
import org.bukkit.entity.Ghast;
import org.bukkit.entity.Guardian;
import org.bukkit.entity.Hoglin;
import org.bukkit.entity.Husk;
import org.bukkit.entity.Illusioner;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Mob;
import org.bukkit.entity.Phantom;
import org.bukkit.entity.PigZombie;
import org.bukkit.entity.Piglin;
import org.bukkit.entity.PiglinAbstract;
import org.bukkit.entity.Pillager;
import org.bukkit.entity.Player;
import org.bukkit.entity.Raider;
import org.bukkit.entity.Ravager;
import org.bukkit.entity.Sheep;
import org.bukkit.entity.Shulker;
import org.bukkit.entity.Skeleton;
import org.bukkit.entity.Spellcaster;
import org.bukkit.entity.SulfurCube;
import org.bukkit.entity.Vex;
import org.bukkit.entity.Vindicator;
import org.bukkit.entity.Warden;
import org.bukkit.entity.Witch;
import org.bukkit.entity.Wither;
import org.bukkit.entity.Zombie;
import org.bukkit.entity.ZombieVillager;
import org.bukkit.event.entity.CreeperPowerEvent.PowerCause;
import org.bukkit.event.entity.CreeperPowerEvent;
import org.bukkit.inventory.EntityEquipment;
import org.bukkit.inventory.ItemStack;
import org.bukkit.material.MaterialData;
import org.jspecify.annotations.Nullable;

/** The species methods of monsters, raiders and bosses. */
final class SpeciesMonsters {

    // Vanilla direction ids.
    private static final BlockFace[] FACES = {BlockFace.DOWN, BlockFace.UP, BlockFace.NORTH, BlockFace.SOUTH,
        BlockFace.WEST, BlockFace.EAST};

    private SpeciesMonsters() {
    }

    static void register() {
        creeper();
        enderman();
        zombies();
        skeletons();
        piglins();
        raiders();
        flyers();
        bosses();
        cubes();
    }

    // Lights or puts out a creeper unless a plugin stops it.
    private static @Nullable Object light(int id, Creeper creeper, boolean lit) {
        if (flag(id, "ignited") == lit) {
            return null;
        }
        CreeperIgniteEvent event = new CreeperIgniteEvent(creeper, lit);
        return event.callEvent() ? put(id, "ignited", event.isIgnited()) : null;
    }

    private static void creeper() {
        Class<?> c = Creeper.class;
        on(c, "isPowered", 0, (id, s, a) -> flag(id, "powered"));
        on(c, "setPowered", 1, (id, s, a) -> {
            boolean powered = (Boolean) a[0];
            PowerCause cause = powered ? PowerCause.SET_ON : PowerCause.SET_OFF;
            return new CreeperPowerEvent((Creeper) s, cause).callEvent() ? put(id, "powered", powered) : null;
        });
        on(c, "isIgnited", 0, (id, s, a) -> flag(id, "ignited"));
        on(c, "setIgnited", 1, (id, s, a) -> light(id, (Creeper) s, (Boolean) a[0]));
        on(c, "ignite", 0, (id, s, a) -> light(id, (Creeper) s, true));
        on(c, "ignite", 1, (id, s, a) -> {
            Entity by = (Entity) Objects.requireNonNull(a[0], "entity");
            put(id, "igniter", by.getEntityId());
            return light(id, (Creeper) s, true);
        });
        on(c, "getIgniter", 0, (id, s, a) -> MobState.entity(num(id, "igniter", -1)));
        integer(c, "getFuseTicks", "setFuseTicks", "fuse_ticks", 0);
        on(c, "getMaxFuseTicks", 0, (id, s, a) -> num(id, "max_fuse", 30));
        on(c, "setMaxFuseTicks", 1, (id, s, a) -> {
            if ((Integer) a[0] < 0) {
                throw new IllegalArgumentException("ticks < 0");
            }
            return put(id, "max_fuse", a[0]);
        });
        on(c, "getExplosionRadius", 0, (id, s, a) -> num(id, "explosion_radius", 3));
        on(c, "setExplosionRadius", 1, (id, s, a) -> {
            if ((Integer) a[0] < 0) {
                throw new IllegalArgumentException("radius < 0");
            }
            return put(id, "explosion_radius", a[0]);
        });
        on(c, "explode", 0, (id, s, a) -> MobState.act(id, "explode", null));
    }

    private static @Nullable BlockData carried(int id) {
        long state = num(id, "carried_block", 0);
        return state == 0 ? null : StateBlockData.ofState((int) state);
    }

    @SuppressWarnings("removal")
    private static void enderman() {
        Class<?> c = Enderman.class;
        on(c, "getCarriedBlock", 0, (id, s, a) -> carried(id));
        on(c, "setCarriedBlock", 1,
                (id, s, a) -> put(id, "carried_block", a[0] == null ? 0 : StateBlockData.stateOf((BlockData) a[0])));
        on(c, "getCarriedMaterial", 0, (id, s, a) -> {
            BlockData data = carried(id);
            return data == null ? new MaterialData(Material.AIR) : LegacyData.materialData(data);
        });
        on(c, "setCarriedMaterial", 1, (id, s, a) -> {
            MaterialData m = (MaterialData) a[0];
            BlockData data = m == null ? Material.AIR.createBlockData()
                    : LegacyData.blockData(m);
            return put(id, "carried_block", data.getMaterial().isAir() ? 0 : StateBlockData.stateOf(data));
        });
        bool(c, "isScreaming", "setScreaming", "screaming");
        bool(c, "hasBeenStaredAt", "setHasBeenStaredAt", "stared_at");
        MobState.Call random = (id, s, a) -> MobState.act(id, "teleport_random", null) instanceof Long l && l != 0;
        on(c, "teleport", 0, random);
        on(c, "teleportRandomly", 0, random);
        on(c, "teleportTowards", 1, (id, s, a) -> {
            Entity to = (Entity) Objects.requireNonNull(a[0], "entity");
            return MobState.act(id, "teleport_towards", to.getEntityId()) instanceof Long l && l != 0;
        });
    }

    private static boolean converting(int id, String key) {
        return num(id, key, -1) >= 0;
    }

    private static int conversion(int id, String key) {
        if (!converting(id, key)) {
            throw new IllegalStateException("Entity not converting");
        }
        return (int) num(id, key, -1);
    }

    private static void zombies() {
        // Zombie villagers convert by the cure.
        Class<?> zv = ZombieVillager.class;
        on(zv, "isConverting", 0, (id, s, a) -> converting(id, "cure_time"));
        on(zv, "getConversionTime", 0, (id, s, a) -> conversion(id, "cure_time"));
        on(zv, "setConversionTime", 1, (id, s, a) -> put(id, "cure_time", a[0]));
        on(zv, "setConversionTime", 2,
                (id, s, a) -> put(id, (Boolean) a[1] ? "cure_time" : "cure_time_quiet", a[0]));
        on(zv, "getConversionPlayer", 0, (id, s, a) -> {
            UUID u = MobState.uuid(MobState.text(id, "cure_player"));
            return u == null ? null : Bukkit.getOfflinePlayer(u);
        });
        on(zv, "setConversionPlayer", 1, (id, s, a) -> {
            if (!converting(id, "cure_time")) {
                return null;
            }
            return put(id, "cure_player", a[0] == null ? "" : ((OfflinePlayer) a[0]).getUniqueId().toString());
        });
        on(zv, "getVillagerProfession", 0, (id, s, a) -> SpeciesVillagers.profession(id));
        on(zv, "setVillagerProfession", 1, (id, s, a) -> put(id, "profession", MobState.key(a[0])));
        on(zv, "getVillagerType", 0, (id, s, a) -> SpeciesVillagers.villagerType(id));
        on(zv, "setVillagerType", 1, (id, s, a) -> put(id, "villager_type", MobState.key(a[0])));
        Class<?> pz = PigZombie.class;
        on(pz, "isConverting", 0, (id, s, a) -> false);
        on(pz, "getConversionTime", 0, (id, s, a) -> {
            throw new UnsupportedOperationException("Not supported by this zombie type");
        });
        on(pz, "setConversionTime", 1, (id, s, a) -> {
            throw new UnsupportedOperationException("Not supported by this zombie type");
        });
        on(pz, "stopDrowning", 0, (id, s, a) -> {
            throw new UnsupportedOperationException("Not supported by this Entity.");
        });
        integer(pz, "getAnger", "setAnger", "anger", 0);
        bool(pz, "isAngry", "setAngry", "angry");
        Class<?> z = Zombie.class;
        bool(z, "canBreakDoors", "setCanBreakDoors", "can_break_doors");
        bool(z, "isArmsRaised", "setArmsRaised", "arms_raised");
        bool(z, "shouldBurnInDay", "setShouldBurnInDay", "burn_in_day");
        for (Class<?> c : new Class<?>[] {Husk.class, Zombie.class}) {
            on(c, "isConverting", 0, (id, s, a) -> converting(id, "drowned_conversion"));
            on(c, "getConversionTime", 0, (id, s, a) -> conversion(id, "drowned_conversion"));
            on(c, "setConversionTime", 1, (id, s, a) -> put(id, "drowned_conversion", a[0]));
        }
        on(z, "isDrowning", 0, (id, s, a) -> converting(id, "drowned_conversion"));
        on(z, "startDrowning", 1, (id, s, a) -> put(id, "drowned_conversion", a[0]));
        on(z, "stopDrowning", 0, (id, s, a) -> put(id, "drowned_conversion", -1));
        on(z, "isVillager", 0, (id, s, a) -> s instanceof ZombieVillager);
        on(z, "setVillager", 1, (id, s, a) -> {
            throw new UnsupportedOperationException("Not supported.");
        });
        on(z, "getVillagerProfession", 0, (id, s, a) -> null);
        on(z, "setVillagerProfession", 1, (id, s, a) -> {
            throw new UnsupportedOperationException("Not supported.");
        });
    }

    @SuppressWarnings("deprecation")
    private static void skeletons() {
        on(AbstractSkeleton.class, "getSkeletonType", 0, (id, s, a) -> switch (kind(s)) {
            case "wither_skeleton" -> Skeleton.SkeletonType.WITHER;
            case "stray" -> Skeleton.SkeletonType.STRAY;
            case "bogged" -> Skeleton.SkeletonType.BOGGED;
            case "parched" -> Skeleton.SkeletonType.PARCHED;
            default -> Skeleton.SkeletonType.NORMAL;
        });
        on(AbstractSkeleton.class, "setSkeletonType", 1, (id, s, a) -> {
            throw new UnsupportedOperationException("Not supported.");
        });
        bool(AbstractSkeleton.class, "shouldBurnInDay", "setShouldBurnInDay", "burn_in_day");
        on(Skeleton.class, "isConverting", 0, (id, s, a) -> converting(id, "stray_conversion"));
        on(Skeleton.class, "getConversionTime", 0, (id, s, a) -> conversion(id, "stray_conversion"));
        on(Skeleton.class, "setConversionTime", 1, (id, s, a) -> put(id, "stray_conversion", a[0]));
        integer(Skeleton.class, "inPowderedSnowTime", null, "powder_snow_time", 0);
    }

    // Outside a piglin safe world.
    private static boolean zombifying(int id, Object self) {
        World w = ((Entity) self).getWorld();
        return w.getEnvironment() != World.Environment.NETHER && !flag(id, "immune_zombification")
                && ((Mob) self).hasAI();
    }

    // The extra barter or interest items.
    private static Set<Material> materials(int id, String key) {
        Set<Material> set = EnumSet.noneOf(Material.class);
        for (String k : text(id, key + "_list").split(",")) {
            Material m = k.isEmpty() ? null : Material.matchMaterial(k);
            if (m != null) {
                set.add(m);
            }
        }
        return set;
    }

    private static boolean editMaterials(int id, String key, Object m, boolean add) {
        if (m == null) {
            throw new IllegalArgumentException("material cannot be null");
        }
        Set<Material> set = materials(id, key);
        boolean changed = add ? set.add((Material) m) : set.remove(m);
        StringJoiner keys = new StringJoiner(",");
        for (Material each : set) {
            keys.add(each.getKey().toString());
        }
        put(id, key + "_list", keys.toString());
        return changed;
    }

    private static void piglins() {
        for (Class<?> c : new Class<?>[] {PiglinAbstract.class, Hoglin.class}) {
            bool(c, "isImmuneToZombification", "setImmuneToZombification", "immune_zombification");
            on(c, "isConverting", 0, (id, s, a) -> zombifying(id, s));
            on(c, "getConversionTime", 0, (id, s, a) -> {
                if (!zombifying(id, s)) {
                    throw new IllegalStateException("Entity not converting");
                }
                return num(id, "time_in_overworld", 0);
            });
            on(c, "setConversionTime", 1, (id, s, a) -> {
                int time = (Integer) a[0];
                if (time < 0) {
                    put(id, "time_in_overworld", -1);
                    return put(id, "immune_zombification", false);
                }
                return put(id, "time_in_overworld", time);
            });
        }
        on(Hoglin.class, "isAbleToBeHunted", 0, (id, s, a) -> !flag(id, "cannot_be_hunted"));
        on(Hoglin.class, "setIsAbleToBeHunted", 1, (id, s, a) -> put(id, "cannot_be_hunted", !(Boolean) a[0]));
        Class<?> p = Piglin.class;
        on(p, "isAbleToHunt", 0, (id, s, a) -> !flag(id, "cannot_hunt"));
        on(p, "setIsAbleToHunt", 1, (id, s, a) -> put(id, "cannot_hunt", !(Boolean) a[0]));
        on(p, "isDancing", 0, (id, s, a) -> flag(id, "dancing"));
        on(p, "setDancing", 1, (id, s, a) -> put(id, "dancing", a[0] instanceof Boolean b ? b : (Long) a[0] > 0));
        bool(p, "isChargingCrossbow", "setChargingCrossbow", "charging_crossbow");
        on(p, "getBarterList", 0, (id, s, a) -> Collections.unmodifiableSet(materials(id, "barter")));
        on(p, "getInterestList", 0, (id, s, a) -> Collections.unmodifiableSet(materials(id, "interest")));
        on(p, "addBarterMaterial", 1, (id, s, a) -> editMaterials(id, "barter", a[0], true));
        on(p, "removeBarterMaterial", 1, (id, s, a) -> editMaterials(id, "barter", a[0], false));
        on(p, "addMaterialOfInterest", 1, (id, s, a) -> editMaterials(id, "interest", a[0], true));
        on(p, "removeMaterialOfInterest", 1, (id, s, a) -> editMaterials(id, "interest", a[0], false));
        on(Pillager.class, "setChargingAttack", 1, (id, s, a) -> put(id, "charging_crossbow", a[0]));
        on(Piglin.class, "setChargingAttack", 1, (id, s, a) -> put(id, "charging_crossbow", a[0]));
        on(RangedEntity.class, "setChargingAttack", 1, (id, s, a) -> put(id, "arms_raised", a[0]));
        on(RangedEntity.class, "rangedAttack", 2, (id, s, a) -> {
            Entity target = (Entity) Objects.requireNonNull(a[0], "target");
            if ((s instanceof AbstractSkeleton || s instanceof Illusioner) && unarmed((LivingEntity) s)) {
                throw new IllegalArgumentException("Invalid weapon firing an arrow");
            }
            MobState.act(id, "ranged_attack", target.getEntityId() + "," + a[1]);
            return null;
        });
    }

    // True for an archer without anything to shoot with.
    private static boolean unarmed(LivingEntity archer) {
        EntityEquipment gear = archer.getEquipment();
        return gear == null || gear.getItemInMainHand().getType() != Material.BOW
                && gear.getItemInOffHand().isEmpty();
    }

    @SuppressWarnings({"deprecation", "removal"})
    private static void raiders() {
        Class<?> r = Raider.class;
        on(r, "getWave", 0, (id, s, a) -> num(id, "wave", 0));
        on(r, "setWave", 1, (id, s, a) -> {
            if ((Integer) a[0] < 0) {
                throw new IllegalArgumentException("wave must be >= 0");
            }
            return put(id, "wave", a[0]);
        });
        bool(r, "isPatrolLeader", "setPatrolLeader", "patrol_leader");
        bool(r, "isCanJoinRaid", "setCanJoinRaid", "can_join_raid");
        bool(r, "isCelebrating", "setCelebrating", "celebrating");
        on(r, "getPatrolTarget", 0, (id, s, a) -> {
            Location at = MobState.location(id, s, "patrol_target");
            return at == null ? null : at.getBlock();
        });
        on(r, "setPatrolTarget", 1, (id, s, a) -> {
            Block b = (Block) a[0];
            if (b != null && !b.getWorld().equals(((Entity) s).getWorld())) {
                throw new IllegalArgumentException("Block must be in same world");
            }
            return put(id, "patrol_target", b == null ? "" : b.getX() + "," + b.getY() + "," + b.getZ());
        });
        on(r, "getTicksOutsideRaid", 0, (id, s, a) -> num(id, "ticks_outside_raid", 0));
        on(r, "setTicksOutsideRaid", 1, (id, s, a) -> {
            if ((Integer) a[0] < 0) {
                throw new IllegalArgumentException("ticks must be >= 0");
            }
            return put(id, "ticks_outside_raid", a[0]);
        });
        on(r, "getRaid", 0, (id, s, a) -> {
            long raid = num(id, "raid", -1);
            if (raid < 0) {
                return null;
            }
            for (Raid each : ((Entity) s).getWorld().getRaids()) {
                if (each.getId() == raid) {
                    return each;
                }
            }
            return null;
        });
        on(r, "setRaid", 1, (id, s, a) -> put(id, "raid", a[0] == null ? -1 : ((Raid) a[0]).getId()));
        on(r, "getCelebrationSound", 0, (id, s, a) -> {
            String k = kind(s);
            String sound = k.equals("illusioner") ? "entity.illusioner.ambient" : "entity." + k + ".celebrate";
            return Registry.SOUNDS.get(NamespacedKey.minecraft(sound));
        });
        ordinal(Spellcaster.class, "getSpell", "setSpell", "spell", Spellcaster.Spell.class);
        ordinal(Evoker.class, "getCurrentSpell", "setCurrentSpell", "spell", Evoker.Spell.class);
        on(Evoker.class, "getWololoTarget", 0,
                (id, s, a) -> MobState.entity(num(id, "wololo", -1)) instanceof Sheep sheep ? sheep : null);
        on(Evoker.class, "setWololoTarget", 1,
                (id, s, a) -> put(id, "wololo", a[0] == null ? -1 : ((Entity) a[0]).getEntityId()));
        bool(Vindicator.class, "isJohnny", "setJohnny", "johnny");
        integer(Ravager.class, "getAttackTicks", "setAttackTicks", "attack_ticks", 0);
        integer(Ravager.class, "getStunnedTicks", "setStunnedTicks", "stun_ticks", 0);
        integer(Ravager.class, "getRoarTicks", "setRoarTicks", "roar_ticks", 0);
        Class<?> w = Witch.class;
        integer(w, "getPotionUseTimeLeft", "setPotionUseTimeLeft", "drink_ticks", 0);
        bool(w, "isDrinkingPotion", null, "drinking");
        on(w, "getDrinkingPotion", 0, (id, s, a) -> ((LivingEntity) s).getEquipment().getItemInMainHand());
        on(w, "setDrinkingPotion", 1, (id, s, a) -> {
            ItemStack potion = (ItemStack) a[0];
            boolean empty = potion == null || potion.isEmpty();
            if (!empty && potion.getType() != Material.POTION) {
                throw new IllegalArgumentException("must be potion, air, or null");
            }
            ((LivingEntity) s).getEquipment().setItemInMainHand(empty ? null : potion);
            // A potion takes thirty two ticks to drink.
            put(id, "drink_ticks", empty ? 0 : 32);
            return put(id, "drinking", !empty);
        });
    }

    private static int angerTarget(Object entity) {
        if (entity == null) {
            throw new IllegalArgumentException("Entity cannot be null");
        }
        return ((Entity) entity).getEntityId();
    }

    // The anger management of a warden.
    private static void warden() {
        Class<?> w = Warden.class;
        on(w, "getAnger", 1, (id, s, a) -> num(id, "anger_at:" + angerTarget(a[0]), 0));
        on(w, "getHighestAnger", 0, (id, s, a) -> num(id, "highest_anger", 0));
        on(w, "increaseAnger", 2, (id, s, a) -> {
            MobState.act(id, "add_anger", angerTarget(a[0]) + "," + a[1]);
            return null;
        });
        on(w, "setAnger", 2, (id, s, a) -> {
            MobState.act(id, "set_anger", angerTarget(a[0]) + "," + a[1]);
            return null;
        });
        on(w, "clearAnger", 1, (id, s, a) -> {
            MobState.act(id, "clear_anger", angerTarget(a[0]));
            return null;
        });
        on(w, "getEntityAngryAt", 0, (id, s, a) -> MobState.entity(num(id, "angry_at", -1))
                instanceof LivingEntity l ? l : null);
        on(w, "setDisturbanceLocation", 1, (id, s, a) -> {
            if (a[0] == null) {
                throw new IllegalArgumentException("Location cannot be null");
            }
            MobState.act(id, "disturb", MobState.blockText((Location) a[0]));
            return null;
        });
    }

    private static void flyers() {
        Class<?> v = Vex.class;
        bool(v, "isCharging", "setCharging", "charging");
        place(v, "getBound", "setBound", "bound");
        on(v, "hasLimitedLifetime", 0, (id, s, a) -> num(id, "life_ticks", -1) >= 0);
        on(v, "setLimitedLifetime", 1, (id, s, a) -> {
            if (!(Boolean) a[0]) {
                return put(id, "life_ticks", -1);
            }
            return num(id, "life_ticks", -1) >= 0 ? null : put(id, "life_ticks", 0);
        });
        on(v, "getLimitedLifetimeTicks", 0, (id, s, a) -> Math.max(0, num(id, "life_ticks", 0)));
        on(v, "setLimitedLifetimeTicks", 1, (id, s, a) -> put(id, "life_ticks", Math.max(0, (Integer) a[0])));
        // A negative time takes the limit away.
        on(v, "setLifeTicks", 1, (id, s, a) -> put(id, "life_ticks", Math.max(-1, (Integer) a[0])));
        on(v, "getOwner", 0, (id, s, a) -> MobState.entity(num(id, "summoner", -1))
                instanceof LivingEntity owner ? owner : null);
        on(v, "setOwner", 1, (id, s, a) -> put(id, "summoner", a[0] == null ? -1 : ((Entity) a[0]).getEntityId()));
        bool(Ghast.class, "isCharging", "setCharging", "charging");
        on(Ghast.class, "getExplosionPower", 0, (id, s, a) -> num(id, "explosion_power", 1));
        on(Ghast.class, "setExplosionPower", 1, (id, s, a) -> {
            int power = (Integer) a[0];
            if (power < 0 || power > 127) {
                throw new IllegalArgumentException("The explosion power has to be between 0 and 127");
            }
            return put(id, "explosion_power", power);
        });
        Class<?> g = Guardian.class;
        on(g, "getLaserDuration", 0, (id, s, a) -> "elder_guardian".equals(kind(s)) ? 60 : 80);
        on(g, "getLaserTicks", 0, (id, s, a) -> num(id, "laser_ticks", -10));
        on(g, "setLaserTicks", 1, (id, s, a) -> {
            int ticks = (Integer) a[0];
            Preconditions.checkArgument(ticks >= -10, "ticks must be >= %s. Given %s", -10, ticks);
            return put(id, "laser_ticks", ticks);
        });
        on(g, "hasLaser", 0, (id, s, a) -> num(id, "laser_target", 0) > 0);
        on(g, "setLaser", 1, (id, s, a) -> {
            if (!(Boolean) a[0]) {
                put(id, "laser_target", 0);
                return true;
            }
            LivingEntity target = ((Mob) s).getTarget();
            if (target == null) {
                return false;
            }
            put(id, "laser_target", target.getEntityId());
            return true;
        });
        on(g, "isElder", 0, (id, s, a) -> "elder_guardian".equals(kind(s)));
        on(g, "setElder", 1, (id, s, a) -> {
            throw new UnsupportedOperationException("Not supported.");
        });
        bool(g, "isMoving", null, "moving");
        Class<?> p = Phantom.class;
        on(p, "getSize", 0, (id, s, a) -> num(id, "size", 0));
        on(p, "setSize", 1, (id, s, a) -> put(id, "size", Math.max(0, Math.min(64, (Integer) a[0]))));
        place(p, "getAnchorLocation", "setAnchorLocation", "anchor");
        bool(p, "shouldBurnInDay", "setShouldBurnInDay", "burn_in_day");
        on(p, "getSpawningEntity", 0, (id, s, a) -> MobState.uuid(text(id, "spawning_entity")));
        Class<?> sh = Shulker.class;
        on(sh, "getPeek", 0, (id, s, a) -> num(id, "peek", 0) / 100f);
        on(sh, "setPeek", 1, (id, s, a) -> {
            float value = (Float) a[0];
            if (value < 0 || value > 1) {
                throw new IllegalArgumentException("value needs to be in between or equal to 0 and 1");
            }
            return put(id, "peek", (int) (value * 100));
        });
        on(sh, "getAttachedFace", 0, (id, s, a) -> FACES[(int) Math.max(0, Math.min(5, num(id, "attach_face", 0)))]);
        on(sh, "setAttachedFace", 1, (id, s, a) -> {
            int face = Arrays.asList(FACES).indexOf(a[0]);
            if (face < 0) {
                throw new IllegalArgumentException("face must be a block face along an axis");
            }
            return put(id, "attach_face", face);
        });
        on(sh, "getColor", 0, (id, s, a) -> {
            long c = num(id, "color", 16);
            return c >= 0 && c < 16 ? DyeColor.values()[(int) c] : null;
        });
        on(sh, "setColor", 1, (id, s, a) -> put(id, "color", a[0] == null ? 16 : ((DyeColor) a[0]).ordinal()));
        integer(Endermite.class, "getLifetimeTicks", "setLifetimeTicks", "lifetime", 0);
        on(Endermite.class, "isPlayerSpawned", 0, (id, s, a) -> false);
        on(Endermite.class, "setPlayerSpawned", 1, (id, s, a) -> null);
        on(Warden.class, "getAnger", 0, (id, s, a) -> num(id, "anger_level", 0));
        on(Warden.class, "getAngerLevel", 0, (id, s, a) -> {
            long anger = num(id, "anger_level", 0);
            return anger >= 80 ? Warden.AngerLevel.ANGRY : anger >= 40 ? Warden.AngerLevel.AGITATED
                    : Warden.AngerLevel.CALM;
        });
        warden();
        place(Creaking.class, "getHome", null, "home");
        bool(Creaking.class, "isActive", null, "active");
        on(Creaking.class, "activate", 1, (id, s, a) -> {
            Player target = (Player) Objects.requireNonNull(a[0], "player");
            put(id, "active", true);
            ((Mob) s).setTarget(target);
            return null;
        });
        on(Creaking.class, "deactivate", 0, (id, s, a) -> {
            put(id, "active", false);
            ((Mob) s).setTarget(null);
            return null;
        });
    }

    @SuppressWarnings("deprecation")
    private static void bosses() {
        Class<?> w = Wither.class;
        integer(w, "getInvulnerableTicks", "setInvulnerableTicks", "invul", 0);
        integer(w, "getInvulnerabilityTicks", "setInvulnerabilityTicks", "invul", 0);
        on(w, "isCharged", 0, (id, s, a) -> {
            LivingEntity l = (LivingEntity) s;
            return l.getHealth() <= l.getMaxHealth() / 2;
        });
        on(w, "enterInvulnerabilityPhase", 0, (id, s, a) -> {
            LivingEntity l = (LivingEntity) s;
            put(id, "invul", 220);
            put(id, "bar_progress", 0.0);
            l.setHealth(l.getMaxHealth() / 3);
            return null;
        });
        // The bar is the one the wither keeps.
        on(w, "getBossBar", 0, (id, s, a) -> new WitherBossBar(id));
        on(w, "canTravelThroughPortals", 0, (id, s, a) -> flag(id, "portals"));
        on(w, "setCanTravelThroughPortals", 1, (id, s, a) -> put(id, "portals", a[0]));
        on(w, "getTarget", 1, (id, s, a) -> {
            long t = num(id, head((Wither.Head) a[0]), 0);
            return t > 0 && MobState.entity(t) instanceof LivingEntity l ? l : null;
        });
        on(w, "setTarget", 2,
                (id, s, a) -> put(id, head((Wither.Head) a[0]), a[1] == null ? 0 : ((Entity) a[1]).getEntityId()));
        Class<?> d = EnderDragon.class;
        on(d, "getPhase", 0, (id, s, a) -> EnderDragon.Phase.values()[(int) Math.max(0,
                Math.min(EnderDragon.Phase.values().length - 1, num(id, "phase", 10)))]);
        on(d, "setPhase", 1, (id, s, a) -> put(id, "phase", ((EnderDragon.Phase) Objects.requireNonNull(a[0])).ordinal()));
        integer(d, "getDeathAnimationTicks", null, "death_ticks", 0);
        on(d, "getDragonBattle", 0, (id, s, a) -> ((Entity) s).getWorld().getEnderDragonBattle());
        // The bar is the one of the dragon fight.
        on(d, "getBossBar", 0, (id, s, a) -> {
            DragonBattle battle = ((Entity) s).getWorld().getEnderDragonBattle();
            return battle == null ? null : battle.getBossBar();
        });
        on(d, "getPodium", 0, (id, s, a) -> {
            int[] p = MobState.block(MobState.text(id, "podium"));
            World world = ((Entity) s).getWorld();
            return p == null ? new Location(world, 0, 0, 0) : new Location(world, p[0], p[1], p[2]);
        });
        on(d, "setPodium", 1, (id, s, a) -> {
            Location at = (Location) a[0];
            Preconditions.checkArgument(
                    at == null || at.getWorld() == null || at.getWorld().equals(((Entity) s).getWorld()),
                    "You cannot set a podium in a different world to where the dragon is");
            return put(id, "podium", at == null ? "0,0,0" : MobState.blockText(at));
        });
        on(ComplexLivingEntity.class, "getParts", 0, (id, s, a) -> {
            ImmutableSet.Builder<ComplexEntityPart> parts = ImmutableSet.builder();
            for (int i = 0; i < DragonPart.COUNT; i++) {
                parts.add(DragonPart.of((EnderDragon) s, i));
            }
            return parts.build();
        });
    }

    private static String head(Wither.Head h) {
        return switch (Objects.requireNonNull(h, "head")) {
            case CENTER -> "target_center";
            case LEFT -> "target_left";
            case RIGHT -> "target_right";
        };
    }

    private static void cubes() {
        on(AbstractCubeMob.class, "getSize", 0, (id, s, a) -> num(id, "size", 1));
        on(AbstractCubeMob.class, "setSize", 1, (id, s, a) -> put(id, "size", a[0]));
        // Paper saves the wander flag with the slime.
        bool(AbstractCubeMob.class, "canWander", "setWander", "can_wander");
        integer(SulfurCube.class, "getFuseTicks", "setFuseTicks", "max_fuse", -1);
        bool(SulfurCube.class, "canExplode", null, "can_explode");
        on(SulfurCube.class, "ignite", 1,
                (id, s, a) -> MobState.act(id, "ignite", a[0]) instanceof Long l && l != 0);
        on(SulfurCube.class, "ignite", 0,
                (id, s, a) -> MobState.act(id, "ignite", false) instanceof Long l && l != 0);
        on(SulfurCube.class, "swallow", 1, (id, s, a) -> {
            if (a[0] == null) {
                throw new IllegalArgumentException("itemStack cannot be null");
            }
            return MobInventories.swallow(id, (ItemStack) a[0]);
        });
    }
}

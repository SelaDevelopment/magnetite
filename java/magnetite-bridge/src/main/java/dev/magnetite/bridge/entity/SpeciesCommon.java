package dev.magnetite.bridge.entity;

import static dev.magnetite.bridge.entity.MobState.bool;
import static dev.magnetite.bridge.entity.MobState.flag;
import static dev.magnetite.bridge.entity.MobState.integer;
import static dev.magnetite.bridge.entity.MobState.num;
import static dev.magnetite.bridge.entity.MobState.on;
import static dev.magnetite.bridge.entity.MobState.put;
import static dev.magnetite.bridge.entity.MobState.real;
import static dev.magnetite.bridge.entity.MobState.set;
import static dev.magnetite.bridge.entity.MobState.text;

import dev.magnetite.bridge.inventory.MobInventories;
import io.papermc.paper.entity.Bucketable;
import io.papermc.paper.entity.CollarColorable;
import io.papermc.paper.entity.Shearable;
import io.papermc.paper.math.Rotations;
import java.util.ArrayList;
import java.util.Collections;
import java.util.EnumSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.UUID;
import net.kyori.adventure.sound.Sound;
import org.bukkit.DyeColor;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.entity.Ageable;
import org.bukkit.entity.AnimalTamer;
import org.bukkit.entity.Animals;
import org.bukkit.entity.ArmorStand;
import org.bukkit.entity.Breedable;
import org.bukkit.entity.Cat;
import org.bukkit.entity.Entity;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Mob;
import org.bukkit.entity.PiglinAbstract;
import org.bukkit.entity.Projectile;
import org.bukkit.entity.Sheep;
import org.bukkit.entity.Sittable;
import org.bukkit.entity.Steerable;
import org.bukkit.entity.SulfurCube;
import org.bukkit.entity.Tameable;
import org.bukkit.entity.Wolf;
import org.bukkit.entity.Zoglin;
import org.bukkit.entity.Zombie;
import org.bukkit.inventory.EntityEquipment;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.inventory.ItemStack;
import org.bukkit.util.EulerAngle;
import org.jspecify.annotations.Nullable;

/** Riding and flags every entity shares. */
final class SpeciesCommon {

    private static final int SMALL = 1;
    private static final int ARMS = 4;
    private static final int NO_BASE_PLATE = 8;
    private static final int MARKER = 16;

    private SpeciesCommon() {
    }

    /** The vanilla name of the entity type. */
    static String kind(Object self) {
        return ((Entity) self).getType().getKey().getKey();
    }

    private static boolean ride(int vehicle, Entity rider) {
        Unspawned.rides(vehicle, rider);
        return set(vehicle, "ride", rider.getEntityId());
    }

    private static List<Entity> passengers(int id) {
        List<Entity> out = new ArrayList<>();
        for (String part : text(id, "passengers").split(",")) {
            if (!part.isEmpty()) {
                Entity e = MobState.entity(Long.parseLong(part));
                if (e != null) {
                    out.add(e);
                }
            }
        }
        return out;
    }

    static void register() {
        riding();
        armorStand();
        breeding();
        on(Tameable.class, "isTamed", 0, (id, s, a) -> flag(id, "tamed"));
        on(Tameable.class, "setTamed", 1, (id, s, a) -> put(id, "tamed", a[0]));
        on(Tameable.class, "getOwnerUniqueId", 0, (id, s, a) -> MobState.uuid(text(id, "owner")));
        on(Tameable.class, "getOwner", 0, (id, s, a) -> MobState.tamer(MobState.uuid(text(id, "owner"))));
        on(Tameable.class, "setOwner", 1,
                (id, s, a) -> put(id, "owner", a[0] == null ? "" : ((AnimalTamer) a[0]).getUniqueId().toString()));
        bool(Sittable.class, "isSitting", "setSitting", "sitting");
        steering();
        shearing();
        buckets();
        on(Projectile.class, "getShooter", 0, (id, s, a) -> MobState.shooter(id));
        on(Projectile.class, "setShooter", 1,
                (id, s, a) -> put(id, "shooter", a[0] instanceof Entity e ? e.getEntityId() : -1));
        // Mounts, villagers, allays, piglins and pillagers mirror their Rust slots.
        on(InventoryHolder.class, "getInventory", 0, (id, s, a) -> MobInventories.of(id, (InventoryHolder) s));
    }

    private static void riding() {
        on(Entity.class, "getPassengers", 0, (id, s, a) -> passengers(id));
        on(Entity.class, "getPassenger", 0, (id, s, a) -> {
            List<Entity> list = passengers(id);
            return list.isEmpty() ? null : list.get(0);
        });
        on(Entity.class, "isEmpty", 0, (id, s, a) -> passengers(id).isEmpty());
        on(Entity.class, "addPassenger", 1, (id, s, a) -> ride(id, (Entity) a[0]));
        on(Entity.class, "removePassenger", 1, (id, s, a) -> {
            set(id, "unride", ((Entity) a[0]).getEntityId());
            return true;
        });
        on(Entity.class, "eject", 0, (id, s, a) -> !passengers(id).isEmpty() && set(id, "eject", null));
        on(Entity.class, "setPassenger", 1, (id, s, a) -> {
            set(id, "eject", null);
            return a[0] != null && ride(id, (Entity) a[0]);
        });
        on(Entity.class, "getVehicle", 0, (id, s, a) -> MobState.entity(num(id, "vehicle", -1)));
        on(Entity.class, "isInsideVehicle", 0, (id, s, a) -> num(id, "vehicle", -1) >= 0);
        on(Entity.class, "leaveVehicle", 0, (id, s, a) -> num(id, "vehicle", -1) >= 0 && set(id, "leave", null));
        on(Entity.class, "isLeashed", 0, (id, s, a) -> num(id, "leash_holder", -1) >= 0);
        on(Entity.class, "getLeashHolder", 0, (id, s, a) -> {
            Entity holder = MobState.entity(num(id, "leash_holder", -1));
            if (holder == null) {
                throw new IllegalStateException("Entity not leashed");
            }
            return holder;
        });
        for (String n : new String[] {"Glowing", "Silent", "Invulnerable", "Invisible"}) {
            String key = n.toLowerCase(Locale.ROOT);
            bool(Entity.class, "is" + n, "set" + n, key);
        }
        bool(Entity.class, "hasGravity", "setGravity", "gravity");
        on(Entity.class, "setFireTicks", 1, (id, s, a) -> put(id, "fire_ticks", a[0]));
        on(Entity.class, "getMaxFireTicks", 0, (id, s, a) -> 0);
        integer(Entity.class, "getFreezeTicks", "setFreezeTicks", "freeze_ticks", 0);
        on(Entity.class, "getMaxFreezeTicks", 0, (id, s, a) -> 140);
        on(Entity.class, "isFrozen", 0, (id, s, a) -> num(id, "freeze_ticks", 0) >= 140);
        on(Entity.class, "getFallDistance", 0, (id, s, a) -> real(id, "fall_distance", 0));
        on(Entity.class, "setFallDistance", 1, (id, s, a) -> put(id, "fall_distance", a[0]));
        on(LivingEntity.class, "getRemoveWhenFarAway", 0,
                (id, s, a) -> s instanceof Mob && !flag(id, "persistent"));
        on(LivingEntity.class, "setRemoveWhenFarAway", 1, (id, s, a) -> put(id, "persistent", !(Boolean) a[0]));
    }

    private static int filterBit(EquipmentSlot slot) {
        return switch (slot) {
            case HAND -> 0;
            case OFF_HAND -> 5;
            case FEET -> 1;
            case LEGS -> 2;
            case CHEST -> 3;
            case HEAD -> 4;
            case BODY -> 6;
            case SADDLE -> 7;
        };
    }

    private static @Nullable Object stand(int id, int bit, @Nullable Object on) {
        int flags = (int) num(id, "stand_flags", 0);
        // The base plate bit is set when there is none.
        boolean inverted = bit == NO_BASE_PLATE;
        if (on == null) {
            return ((flags & bit) != 0) != inverted;
        }
        boolean want = (Boolean) on != inverted;
        set(id, "stand_flags", want ? flags | bit : flags & ~bit);
        return null;
    }

    private static EulerAngle pose(int id, String key) {
        String[] p = text(id, key).split(",");
        if (p.length != 3) {
            return EulerAngle.ZERO;
        }
        return new EulerAngle(Math.toRadians(Double.parseDouble(p[0])), Math.toRadians(Double.parseDouble(p[1])),
                Math.toRadians(Double.parseDouble(p[2])));
    }

    private static Rotations rotations(int id, String key) {
        EulerAngle a = pose(id, key);
        return Rotations.ofDegrees(Math.toDegrees(a.getX()), Math.toDegrees(a.getY()), Math.toDegrees(a.getZ()));
    }

    private static @Nullable Object setPose(int id, String key, EulerAngle a) {
        return put(id, key, (float) Math.toDegrees(a.getX()) + "," + (float) Math.toDegrees(a.getY()) + ","
                + (float) Math.toDegrees(a.getZ()));
    }

    private static @Nullable Object setRotations(int id, String key, Rotations r) {
        return put(id, key, (float) r.x() + "," + (float) r.y() + "," + (float) r.z());
    }

    private static EntityEquipment gear(Object self) {
        EntityEquipment e = ((LivingEntity) self).getEquipment();
        if (e == null) {
            throw new IllegalStateException("No equipment");
        }
        return e;
    }

    // Disabled slots.
    private static @Nullable Object disable(int id, Set<EquipmentSlot> slots) {
        int disabled = 0;
        for (EquipmentSlot slot : slots) {
            if (slot == EquipmentSlot.OFF_HAND) {
                continue;
            }
            int bit = filterBit(slot);
            disabled |= (1 << bit) | (1 << (bit + 8)) | (1 << (bit + 16));
        }
        return put(id, "stand_disabled", disabled);
    }

    private static Set<EquipmentSlot> disabled(int id) {
        int mask = (int) num(id, "stand_disabled", 0);
        Set<EquipmentSlot> out = EnumSet.noneOf(EquipmentSlot.class);
        for (EquipmentSlot slot : EquipmentSlot.values()) {
            if ((mask & (1 << filterBit(slot))) != 0) {
                out.add(slot);
            }
        }
        return out;
    }

    // A stand without arms holds nothing.
    private static Set<EquipmentSlot> closed(int id) {
        Set<EquipmentSlot> out = disabled(id);
        if (!Boolean.TRUE.equals(stand(id, ARMS, null))) {
            out.add(EquipmentSlot.HAND);
            out.add(EquipmentSlot.OFF_HAND);
        }
        return out;
    }

    private static int lockBit(Object slot, Object type) {
        return 1 << (filterBit((EquipmentSlot) slot) + ((ArmorStand.LockType) type).ordinal() * 8);
    }

    private static void armorStand() {
        Class<?> c = ArmorStand.class;
        on(c, "isSmall", 0, (id, s, a) -> stand(id, SMALL, null));
        on(c, "setSmall", 1, (id, s, a) -> stand(id, SMALL, a[0]));
        on(c, "hasArms", 0, (id, s, a) -> stand(id, ARMS, null));
        on(c, "setArms", 1, (id, s, a) -> stand(id, ARMS, a[0]));
        on(c, "hasBasePlate", 0, (id, s, a) -> stand(id, NO_BASE_PLATE, null));
        on(c, "setBasePlate", 1, (id, s, a) -> stand(id, NO_BASE_PLATE, a[0]));
        on(c, "isMarker", 0, (id, s, a) -> stand(id, MARKER, null));
        on(c, "setMarker", 1, (id, s, a) -> stand(id, MARKER, a[0]));
        on(c, "isVisible", 0, (id, s, a) -> !flag(id, "invisible"));
        on(c, "setVisible", 1, (id, s, a) -> put(id, "invisible", !(Boolean) a[0]));
        String[][] parts = {{"Head", "pose_head"}, {"Body", "pose_body"}, {"LeftArm", "pose_left_arm"},
            {"RightArm", "pose_right_arm"}, {"LeftLeg", "pose_left_leg"}, {"RightLeg", "pose_right_leg"}};
        for (String[] p : parts) {
            String key = p[1];
            on(c, "get" + p[0] + "Pose", 0, (id, s, a) -> pose(id, key));
            on(c, "set" + p[0] + "Pose", 1, (id, s, a) -> setPose(id, key, (EulerAngle) a[0]));
            on(c, "get" + p[0] + "Rotations", 0, (id, s, a) -> rotations(id, key));
            on(c, "set" + p[0] + "Rotations", 1, (id, s, a) -> setRotations(id, key, (Rotations) a[0]));
        }
        on(c, "getItemInHand", 0, (id, s, a) -> gear(s).getItemInMainHand());
        on(c, "setItemInHand", 1, (id, s, a) -> {
            gear(s).setItemInMainHand((ItemStack) a[0]);
            return null;
        });
        on(c, "getHelmet", 0, (id, s, a) -> gear(s).getHelmet());
        on(c, "getChestplate", 0, (id, s, a) -> gear(s).getChestplate());
        on(c, "getLeggings", 0, (id, s, a) -> gear(s).getLeggings());
        on(c, "getBoots", 0, (id, s, a) -> gear(s).getBoots());
        on(c, "setHelmet", 1, (id, s, a) -> {
            gear(s).setHelmet((ItemStack) a[0]);
            return null;
        });
        on(c, "setChestplate", 1, (id, s, a) -> {
            gear(s).setChestplate((ItemStack) a[0]);
            return null;
        });
        on(c, "setLeggings", 1, (id, s, a) -> {
            gear(s).setLeggings((ItemStack) a[0]);
            return null;
        });
        on(c, "setBoots", 1, (id, s, a) -> {
            gear(s).setBoots((ItemStack) a[0]);
            return null;
        });
        on(c, "getItem", 1, (id, s, a) -> gear(s).getItem((EquipmentSlot) a[0]));
        on(c, "setItem", 2, (id, s, a) -> {
            gear(s).setItem((EquipmentSlot) a[0], (ItemStack) a[1]);
            return null;
        });
        on(c, "getDisabledSlots", 0, (id, s, a) -> closed(id));
        on(c, "isSlotDisabled", 1, (id, s, a) -> closed(id).contains((EquipmentSlot) a[0]));
        on(c, "setDisabledSlots", 1, (id, s, a) -> {
            Set<EquipmentSlot> slots = EnumSet.noneOf(EquipmentSlot.class);
            Collections.addAll(slots, (EquipmentSlot[]) a[0]);
            return disable(id, slots);
        });
        on(c, "addDisabledSlots", 1, (id, s, a) -> {
            Set<EquipmentSlot> slots = disabled(id);
            Collections.addAll(slots, (EquipmentSlot[]) a[0]);
            return disable(id, slots);
        });
        on(c, "removeDisabledSlots", 1, (id, s, a) -> {
            Set<EquipmentSlot> slots = disabled(id);
            for (EquipmentSlot slot : (EquipmentSlot[]) a[0]) {
                slots.remove(slot);
            }
            return disable(id, slots);
        });
        on(c, "addEquipmentLock", 2,
                (id, s, a) -> put(id, "stand_disabled", num(id, "stand_disabled", 0) | lockBit(a[0], a[1])));
        on(c, "removeEquipmentLock", 2,
                (id, s, a) -> put(id, "stand_disabled", num(id, "stand_disabled", 0) & ~lockBit(a[0], a[1])));
        on(c, "hasEquipmentLock", 2, (id, s, a) -> (num(id, "stand_disabled", 0) & lockBit(a[0], a[1])) != 0);
        // Paper saves the tick switch once a plugin set it.
        bool(c, "canMove", "setCanMove", "can_move");
        bool(c, "canTick", "setCanTick", "can_tick");
    }

    private static int age(int id) {
        return (int) num(id, "age", 0);
    }

    /** True for the mobs that never grow up nor breed. */
    static boolean neverGrows(Object self) {
        return self instanceof Zombie || self instanceof PiglinAbstract
                || self instanceof Zoglin;
    }

    private static void breeding() {
        // A mob can breed when its age is zero. Zombies and piglins never do.
        for (Class<?> c : new Class<?>[] {Ageable.class, Breedable.class}) {
            on(c, "canBreed", 0, (id, s, a) -> !neverGrows(s) && !(s instanceof SulfurCube) && age(id) == 0);
            on(c, "setBreed", 1, (id, s, a) -> {
                if (neverGrows(s)) {
                    return null;
                }
                if ((Boolean) a[0]) {
                    return put(id, "age", 0);
                }
                return age(id) >= 0 ? put(id, "age", 6000) : null;
            });
            on(c, "getAgeLock", 0, (id, s, a) -> !neverGrows(s) && flag(id, "age_locked"));
            on(c, "setAgeLock", 1, (id, s, a) -> neverGrows(s) ? null : put(id, "age_locked", a[0]));
        }
        for (Class<?> c : new Class<?>[] {Wolf.class, Cat.class,
            CollarColorable.class}) {
            on(c, "getCollarColor", 0, (id, s, a) -> DyeColor.values()[(int) num(id, "collar_color", 14) & 15]);
            on(c, "setCollarColor", 1, (id, s, a) -> {
                if (a[0] == null) {
                    throw new IllegalArgumentException("color cannot be null");
                }
                return put(id, "collar_color", ((DyeColor) a[0]).ordinal());
            });
        }
        // The growing age.
        on(Ageable.class, "getAge", 0, (id, s, a) -> num(id, "age", 0));
        on(Ageable.class, "setAge", 1, (id, s, a) -> put(id, "age", a[0]));
        on(Animals.class, "getLoveModeTicks", 0, (id, s, a) -> num(id, "love_ticks", 0));
        on(Animals.class, "setLoveModeTicks", 1, (id, s, a) -> {
            if ((Integer) a[0] < 0) {
                throw new IllegalArgumentException("Love mode ticks must be positive or 0");
            }
            return put(id, "love_ticks", a[0]);
        });
        on(Animals.class, "isLoveMode", 0, (id, s, a) -> num(id, "love_ticks", 0) > 0);
        on(Animals.class, "getBreedCause", 0, (id, s, a) -> MobState.uuid(text(id, "love_cause")));
        on(Animals.class, "setBreedCause", 1, (id, s, a) -> put(id, "love_cause", a[0] == null ? "" : a[0].toString()));
        on(Animals.class, "isBreedItem", 1, (id, s, a) -> {
            Material m = a[0] instanceof ItemStack stack ? stack.getType() : (Material) a[0];
            return m != null && flag(id, "breed_item:" + m.getKey());
        });
    }

    private static void steering() {
        bool(Steerable.class, "hasSaddle", "setSaddle", "saddle");
        on(Steerable.class, "getBoostTicks", 0, (id, s, a) -> num(id, "boost_ticks", 0));
        on(Steerable.class, "setBoostTicks", 1, (id, s, a) -> {
            if ((Integer) a[0] < 0) {
                throw new IllegalArgumentException("ticks must be >= 0");
            }
            return put(id, "boost_ticks", a[0]);
        });
        on(Steerable.class, "getCurrentBoostTicks", 0, (id, s, a) -> num(id, "boost_current", 0));
        on(Steerable.class, "setCurrentBoostTicks", 1, (id, s, a) -> {
            int max = (int) num(id, "boost_ticks", 0);
            int ticks = (Integer) a[0];
            if (ticks < 0 || ticks > max) {
                throw new IllegalArgumentException("boost ticks must not exceed 0 or " + max + " (inclusive)");
            }
            return put(id, "boost_current", ticks);
        });
        on(Steerable.class, "getSteerMaterial", 0, (id, s, a) -> "strider".equals(kind(s))
                ? Material.WARPED_FUNGUS_ON_A_STICK : Material.CARROT_ON_A_STICK);
    }

    @SuppressWarnings("removal")
    private static void shearing() {
        Class<?> c = Shearable.class;
        on(c, "readyToBeSheared", 0, (id, s, a) -> flag(id, "ready_to_shear"));
        on(c, "shear", 1, (id, s, a) -> {
            MobState.act(id, "shear", ((Sound.Source) a[0]).ordinal());
            return null;
        });
        on(c, "shear", 0, (id, s, a) -> {
            MobState.act(id, "shear", Sound.Source.PLAYER.ordinal());
            return null;
        });
        bool(org.bukkit.entity.Shearable.class, "isSheared", "setSheared", "sheared");
        on(Sheep.class, "getColor", 0,
                (id, s, a) -> DyeColor.values()[(int) num(id, "wool_color", 0) & 15]);
        on(Sheep.class, "setColor", 1,
                (id, s, a) -> put(id, "wool_color", a[0] == null ? 0 : ((DyeColor) a[0]).ordinal()));
    }

    private static void buckets() {
        Class<?> c = Bucketable.class;
        bool(c, "isFromBucket", "setFromBucket", "from_bucket");
        on(c, "getBaseBucketItem", 0, (id, s, a) -> {
            Material m = Material.matchMaterial(kind(s) + "_bucket");
            return m == null ? ItemStack.empty() : new ItemStack(m);
        });
        on(c, "getPickupSound", 0, (id, s, a) -> {
            String k = kind(s);
            String sound = switch (k) {
                case "axolotl", "tadpole", "sulfur_cube" -> "item.bucket.fill_" + k;
                default -> "item.bucket.fill_fish";
            };
            return Registry.SOUNDS.get(NamespacedKey.minecraft(sound));
        });
    }

    /** The uuid text of a tamer or player. */
    static String uuidText(@Nullable Object who) {
        if (who instanceof AnimalTamer t) {
            return t.getUniqueId().toString();
        }
        return who instanceof UUID u ? u.toString() : "";
    }
}

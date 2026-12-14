package dev.magnetite.testplugin;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.TreeSet;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicBoolean;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.Sound;
import org.bukkit.SoundCategory;
import org.bukkit.World;
import org.bukkit.attribute.Attribute;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Cow;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityCategory;
import org.bukkit.entity.Player;
import org.bukkit.entity.SpawnCategory;
import org.bukkit.entity.Zombie;
import org.bukkit.event.entity.EntityDamageByEntityEvent;
import org.bukkit.metadata.FixedMetadataValue;
import org.bukkit.persistence.PersistentDataType;
import org.bukkit.plugin.java.JavaPlugin;

/** Entity, LivingEntity and Mob methods on mobs, read back two ticks later, behind mt entityapi. */
@SuppressWarnings({"deprecation", "removal"})
final class EntityApiChecks {

    private static final Set<String> COMMON = Set.of("Entity", "LivingEntity", "Mob", "Creature", "Damageable",
            "Attributable", "Nameable", "CommandSender", "Permissible", "ServerOperator", "PersistentDataHolder",
            "PersistentDataViewHolder", "Lootable", "Leashable", "Frictional", "Metadatable", "ProjectileSource",
            "DataComponentView", "Monster");

    private EntityApiChecks() {
    }

    private static Location at(World w, double x) {
        return new Location(w, x, -60, 4.5);
    }

    private static Object zero(Class<?> t) {
        if (!t.isPrimitive()) {
            return null;
        }
        if (t == boolean.class) {
            return false;
        }
        if (t == long.class) {
            return 0L;
        }
        if (t == double.class) {
            return 0.0;
        }
        if (t == float.class) {
            return 0F;
        }
        if (t == char.class) {
            return 'a';
        }
        if (t == byte.class) {
            return (byte) 0;
        }
        if (t == short.class) {
            return (short) 0;
        }
        return 0;
    }

    // Calls every common method of a mob with default arguments and lists the unimplemented ones.
    private static Set<String> gaps(Entity probe) {
        Set<String> out = new TreeSet<>();
        for (Method m : probe.getType().getEntityClass().getMethods()) {
            if (Modifier.isStatic(m.getModifiers()) || m.isDefault()
                    || !COMMON.contains(m.getDeclaringClass().getSimpleName())) {
                continue;
            }
            Object[] args = new Object[m.getParameterCount()];
            for (int i = 0; i < args.length; i++) {
                args[i] = zero(m.getParameterTypes()[i]);
            }
            try {
                m.invoke(probe, args);
            } catch (InvocationTargetException e) {
                Throwable t = e.getCause();
                if (t instanceof UnsupportedOperationException
                        && String.valueOf(t.getMessage()).startsWith("Magnetite does not implement")) {
                    out.add(m.getDeclaringClass().getSimpleName() + "." + m.getName());
                }
            } catch (ReflectiveOperationException | RuntimeException e) {
                // Only the not implemented error counts.
            }
        }
        return out;
    }

    private static Entity fresh(World w, Entity e) {
        for (Entity other : w.getEntities()) {
            if (other.getUniqueId().equals(e.getUniqueId())) {
                return other;
            }
        }
        return e;
    }

    /** Runs the checks. */
    static void run(JavaPlugin plugin, CommandSender sender) {
        World w = Bukkit.getWorlds().get(0);
        Player player = sender instanceof Player p ? p : null;
        List<String> out = new ArrayList<>();
        try {
            Zombie probe = w.spawn(at(w, 40.5), Zombie.class);
            Set<String> gaps = gaps(probe);
            out.add("gaps " + gaps.size() + " " + gaps);
            probe.remove();
            Zombie z = w.spawn(at(w, 2.5), Zombie.class);
            Cow cow = w.spawn(at(w, 5.5), Cow.class);
            // The hurt cow panics and may drop its path, so another one walks.
            Cow walker = w.spawn(at(w, 12.5), Cow.class);
            NamespacedKey key = new NamespacedKey(plugin, "mark");
            z.getAttribute(Attribute.MAX_ABSORPTION).setBaseValue(10);
            z.setAbsorptionAmount(5);
            cow.setAbsorptionAmount(4);
            z.setMaximumNoDamageTicks(40);
            z.setNoDamageTicks(15);
            z.setMaximumAir(500);
            z.setRemainingAir(100);
            if (player != null) {
                z.setKiller(player);
                cow.damage(1.0, player);
            }
            z.setArrowsInBody(3, false);
            z.setVisualFire(true);
            z.setPersistent(false);
            z.setCollidable(false);
            z.setCanPickupItems(true);
            z.setAware(false);
            z.setLeftHanded(true);
            z.setSneaking(true);
            z.setRotation(90, 10);
            z.getEquipment().setHelmetDropChance(1.0F);
            z.setLootTable(Bukkit.getLootTable(NamespacedKey.minecraft("empty")));
            z.getPersistentDataContainer().set(key, PersistentDataType.STRING, "hi");
            z.setMetadata("mt", new FixedMetadataValue(plugin, 7));
            z.swingMainHand();
            z.playHurtAnimation(0);
            walker.getPathfinder().moveTo(at(w, 16.5), 1.0);
            AtomicBoolean ran = new AtomicBoolean();
            z.getScheduler().run(plugin, t -> ran.set(true), null);
            out.add("set " + z.getAbsorptionAmount() + " " + z.isAware() + " " + walker.getPathfinder().hasPath());
            Bukkit.getScheduler().runTaskLater(plugin, () -> {
                List<String> later = new ArrayList<>();
                try {
                    Zombie z2 = (Zombie) fresh(w, z);
                    Cow c2 = (Cow) fresh(w, cow);
                    later.add("by id " + cow.equals(Bukkit.getEntity(cow.getUniqueId())) + " "
                            + cow.equals(w.getEntity(cow.getUniqueId())) + " "
                            + (Bukkit.getEntity(UUID.randomUUID()) == null) + " "
                            + (player != null && Bukkit.getEntity(player.getUniqueId()) == player));
                    later.add("absorption " + z2.getAbsorptionAmount() + " " + c2.getAbsorptionAmount());
                    later.add("damage ticks " + z2.getMaximumNoDamageTicks() + " " + (z2.getNoDamageTicks() > 0));
                    // On land the air comes back four a tick.
                    int air = z2.getRemainingAir();
                    later.add("air " + z2.getMaximumAir() + " " + (air > 100 && air <= 108));
                    later.add("killer " + (player != null && z2.getKiller() == player) + " "
                            + (player != null && c2.getKiller() == player));
                    later.add("cause " + (c2.getLastDamageCause() instanceof EntityDamageByEntityEvent));
                    later.add("combat " + c2.getCombatTracker().isInCombat() + " "
                            + c2.getCombatTracker().getCombatEntries().size());
                    later.add("arrows " + z2.getArrowsInBody());
                    later.add("flags " + z2.isVisualFire() + " " + z2.isPersistent() + " " + z2.isCollidable() + " "
                            + z2.getCanPickupItems() + " " + z2.isAware() + " " + z2.isLeftHanded() + " "
                            + z2.isSneaking());
                    later.add("yaw " + Math.round(z2.getYaw()) + " " + Math.round(z2.getPitch()));
                    later.add("drop " + z2.getEquipment().getHelmetDropChance());
                    later.add("loot " + z2.getLootTable().getKey());
                    later.add("pdc " + z2.getPersistentDataContainer().get(key, PersistentDataType.STRING));
                    later.add("meta " + (z2.hasMetadata("mt") ? z2.getMetadata("mt").get(0).asInt() : -1));
                    later.add(String.format(Locale.ROOT, "box %.2f %.2f %.2f", z2.getHeight(),
                            z2.getWidth(), z2.getEyeHeight()));
                    later.add("near " + z2.getNearbyEntities(8, 4, 8).stream()
                            .anyMatch(e -> e.getUniqueId().equals(cow.getUniqueId())));
                    later.add("tracked " + (player != null && z2.getTrackedBy().contains(player)));
                    later.add("sounds " + (z2.getSoundCategory() == SoundCategory.HOSTILE) + " "
                            + (c2.getSoundCategory() == SoundCategory.NEUTRAL) + " "
                            + (z2.getHurtSound() == Sound.ENTITY_ZOMBIE_HURT));
                    later.add("category " + (z2.getCategory() == EntityCategory.UNDEAD) + " "
                            + (z2.getSpawnCategory() == SpawnCategory.MONSTER) + " "
                            + (c2.getSpawnCategory() == SpawnCategory.ANIMAL));
                    later.add("scheduler " + ran.get());
                    later.add("sender " + z2.getScoreboardEntryName().equals(z.getUniqueId().toString()) + " "
                            + z2.isOp() + " " + z2.hasPermission("mt.none"));
                    later.add("path " + ((Cow) fresh(w, walker)).getPathfinder().hasPath());
                } catch (Throwable e) {
                    later.add("failed " + e);
                }
                for (String line : later) {
                    sender.sendMessage("entityapi " + line);
                }
                sender.sendMessage("entityapi done");
            }, 2L);
        } catch (Throwable e) {
            out.add("failed " + e);
        }
        for (String line : out) {
            sender.sendMessage("entityapi " + line);
        }
    }
}

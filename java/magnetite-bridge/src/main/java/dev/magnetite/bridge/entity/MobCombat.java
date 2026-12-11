package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.Native;
import io.papermc.paper.world.damagesource.CombatEntry;
import io.papermc.paper.world.damagesource.CombatTracker;
import io.papermc.paper.world.damagesource.FallLocationType;
import java.util.ArrayList;
import java.util.List;
import net.kyori.adventure.text.Component;
import org.bukkit.damage.DamageSource;
import org.bukkit.entity.Entity;
import org.bukkit.entity.LivingEntity;
import org.jspecify.annotations.Nullable;

/** The combat tracker of a non player living entity, reset a while after the last hit. */
final class MobCombat {

    // Ticks after the last hit when the combat ends, in combat with a living attacker and not.
    private static final int COMBAT_RESET = 300;
    private static final int DAMAGE_RESET = 100;

    private final List<CombatEntry> entries = new ArrayList<>();
    private long lastDamageTime;
    private long combatStart;
    private long combatEnd;
    private boolean inCombat;
    private boolean takingDamage;

    /** One recorded hit. */
    private record Entry(DamageSource getDamageSource, float getDamage, @Nullable FallLocationType getFallLocationType,
            float getFallDistance) implements CombatEntry {
    }

    private static long now() {
        return Native.currentTick();
    }

    /** Records a hit, like CombatTracker recordDamage. */
    synchronized void record(LivingEntity victim, DamageSource source, float damage) {
        recheck(victim);
        add(new Entry(source, damage, null, victim.getFallDistance()), victim);
    }

    private void add(CombatEntry entry, LivingEntity victim) {
        entries.add(entry);
        lastDamageTime = now();
        takingDamage = true;
        // Like shouldEnterCombat, a living attacker starts the combat.
        if (!inCombat && !victim.isDead() && entry.getDamageSource().getCausingEntity() instanceof LivingEntity) {
            inCombat = true;
            combatStart = lastDamageTime;
            combatEnd = combatStart;
        }
    }

    // Ends the combat a while after the last hit or once the entity died, like recheckStatus.
    private void recheck(LivingEntity victim) {
        int reset = inCombat ? COMBAT_RESET : DAMAGE_RESET;
        if (takingDamage && (victim.isDead() || now() - lastDamageTime > reset)) {
            takingDamage = false;
            inCombat = false;
            combatEnd = now();
            entries.clear();
        }
    }

    /** The tracker view plugins use. */
    CombatTracker view(LivingEntity victim) {
        MobCombat self = this;
        return new CombatTracker() {
            @Override
            public LivingEntity getEntity() {
                return victim;
            }

            @Override
            public List<CombatEntry> getCombatEntries() {
                synchronized (self) {
                    return new ArrayList<>(entries);
                }
            }

            @Override
            public void setCombatEntries(List<CombatEntry> combatEntries) {
                synchronized (self) {
                    entries.clear();
                    entries.addAll(combatEntries);
                }
            }

            @Override
            public @Nullable CombatEntry computeMostSignificantFall() {
                // Like getMostSignificantFall, the longest fall among the hits.
                synchronized (self) {
                    CombatEntry best = null;
                    for (CombatEntry e : entries) {
                        boolean fall = e.getDamageSource().getDamageType().getKey().getKey().equals("fall");
                        if (fall && (best == null || e.getFallDistance() > best.getFallDistance())) {
                            best = e;
                        }
                    }
                    return best;
                }
            }

            @Override
            public boolean isInCombat() {
                synchronized (self) {
                    recheck(victim);
                    return inCombat;
                }
            }

            @Override
            public boolean isTakingDamage() {
                synchronized (self) {
                    recheck(victim);
                    return takingDamage;
                }
            }

            @Override
            public int getCombatDuration() {
                synchronized (self) {
                    return (int) (inCombat ? now() - combatStart : combatEnd - combatStart);
                }
            }

            @Override
            public void addCombatEntry(CombatEntry combatEntry) {
                synchronized (self) {
                    recheck(victim);
                    add(combatEntry, victim);
                }
            }

            @Override
            public Component getDeathMessage() {
                return deathMessage(victim);
            }

            @Override
            public void resetCombatState() {
                synchronized (self) {
                    takingDamage = false;
                    inCombat = false;
                    combatEnd = now();
                    entries.clear();
                }
            }

            @Override
            public @Nullable FallLocationType calculateFallLocationType() {
                return null;
            }

            @Override
            public int getLastDamageTime() {
                synchronized (self) {
                    return (int) lastDamageTime;
                }
            }
        };
    }

    private static Component name(Entity e) {
        Component custom = e.customName();
        return custom != null ? custom : Component.translatable(e.getType().translationKey());
    }

    // Like getDeathMessage, the message of the last hit, with its attacker when it has one.
    private synchronized Component deathMessage(LivingEntity victim) {
        if (entries.isEmpty()) {
            return Component.translatable("death.attack.generic", name(victim));
        }
        DamageSource source = entries.get(entries.size() - 1).getDamageSource();
        String key = "death.attack." + source.getDamageType().getTranslationKey();
        Entity by = source.getCausingEntity();
        if (by == null) {
            return Component.translatable(key, name(victim));
        }
        return Component.translatable(key + ".player", name(victim), name(by));
    }
}

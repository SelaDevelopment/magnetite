package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.Native;
import io.papermc.paper.datacomponent.DataComponentTypes;
import io.papermc.paper.world.damagesource.CombatEntry;
import io.papermc.paper.world.damagesource.CombatTracker;
import io.papermc.paper.world.damagesource.FallLocationType;
import java.util.ArrayList;
import java.util.List;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.event.ClickEvent;
import org.bukkit.damage.DamageSource;
import org.bukkit.damage.DamageType;
import org.bukkit.damage.DeathMessageType;
import org.bukkit.entity.Entity;
import org.bukkit.entity.LivingEntity;
import org.bukkit.inventory.ItemStack;
import org.bukkit.tag.DamageTypeTags;
import org.jspecify.annotations.Nullable;

/** The combat tracker of a non player living entity. */
final class MobCombat {

    // Ticks after the last hit when the combat ends.
    private static final int COMBAT_RESET = 300;
    private static final int DAMAGE_RESET = 100;
    // Damage or distance from which a fall counts.
    private static final float SIGNIFICANT = 5.0F;
    private static final String DESIGN_ISSUE = "MCPE-28723";
    private static final String DESIGN = "https://bugs.mojang.com/browse/" + DESIGN_ISSUE;

    private final List<CombatEntry> entries = new ArrayList<>();
    private long lastDamageTime;
    private long combatStart;
    private long combatEnd;
    private boolean inCombat;
    private boolean takingDamage;

    private static long now() {
        return Native.currentTick();
    }

    /** Records a hit. */
    synchronized void record(LivingEntity victim, DamageSource source, float damage) {
        recheck(victim);
        add(new MagnetiteCombatEntry(source, damage, null, victim.getFallDistance()), victim);
    }

    private void add(CombatEntry entry, LivingEntity victim) {
        entries.add(entry);
        lastDamageTime = now();
        takingDamage = true;
        // A living attacker starts the combat.
        if (!inCombat && !victim.isDead() && entry.getDamageSource().getCausingEntity() instanceof LivingEntity) {
            inCombat = true;
            combatStart = lastDamageTime;
            combatEnd = combatStart;
        }
    }

    // Ends the combat a while after the last hit or once the entity died.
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
                synchronized (self) {
                    return mostSignificantFall();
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

    // The fall that decides the message.
    private @Nullable CombatEntry mostSignificantFall() {
        CombatEntry best = null;
        float bestFall = 0;
        CombatEntry other = null;
        float otherDamage = 0;
        for (int i = 0; i < entries.size(); i++) {
            CombatEntry entry = entries.get(i);
            DamageType type = entry.getDamageSource().getDamageType();
            boolean always = DamageTypeTags.ALWAYS_MOST_SIGNIFICANT_FALL.isTagged(type);
            float distance = always ? Float.MAX_VALUE : entry.getFallDistance();
            if ((always || DamageTypeTags.IS_FALL.isTagged(type)) && distance > bestFall) {
                best = i > 0 ? entries.get(i - 1) : entry;
                bestFall = distance;
            }
            if (entry.getFallLocationType() != null && (other == null || entry.getDamage() > otherDamage)) {
                other = entry;
                otherDamage = entry.getDamage();
            }
        }
        if (bestFall > SIGNIFICANT && best != null) {
            return best;
        }
        return otherDamage > SIGNIFICANT ? other : null;
    }

    // The message of the last hit.
    private synchronized Component deathMessage(LivingEntity victim) {
        Component name = EntityNames.display(victim);
        if (entries.isEmpty()) {
            return Component.translatable("death.attack.generic", name);
        }
        DamageSource source = entries.getLast().getDamageSource();
        DeathMessageType kind = source.getDamageType().getDeathMessageType();
        CombatEntry fall = mostSignificantFall();
        if (kind == DeathMessageType.FALL_VARIANTS && fall != null) {
            return fallMessage(name, fall, source.getCausingEntity());
        }
        String key = "death.attack." + source.getDamageType().getTranslationKey();
        if (kind == DeathMessageType.INTENTIONAL_GAME_DESIGN) {
            Component link = Component.translatable("chat.square_brackets", Component.translatable(key + ".link"))
                    .clickEvent(ClickEvent.openUrl(DESIGN)).hoverEvent(Component.text(DESIGN_ISSUE));
            return Component.translatable(key + ".message", name, link);
        }
        Entity by = source.getCausingEntity();
        Entity shown = by == null ? source.getDirectEntity() : by;
        if (shown != null) {
            return withWeapon(key, key + ".item", name, shown, by);
        }
        Entity killer = victim.getKiller();
        return killer == null ? Component.translatable(key, name)
                : Component.translatable(key + ".player", name, EntityNames.display(killer));
    }

    private static Component fallMessage(Component name, CombatEntry fall, @Nullable Entity killer) {
        DamageSource source = fall.getDamageSource();
        DamageType type = source.getDamageType();
        if (DamageTypeTags.IS_FALL.isTagged(type) || DamageTypeTags.ALWAYS_MOST_SIGNIFICANT_FALL.isTagged(type)) {
            FallLocationType from = fall.getFallLocationType();
            return Component.translatable(from == null ? "death.fell.accident.generic" : from.translationKey(), name);
        }
        Entity pusher = source.getCausingEntity();
        if (pusher != null && !pusher.equals(killer)) {
            return withWeapon("death.fell.assist", "death.fell.assist.item", name, pusher, pusher);
        }
        return killer == null ? Component.translatable("death.fell.killer", name)
                : withWeapon("death.fell.finish", "death.fell.finish.item", name, killer, killer);
    }

    // Names the weapon of an attacker when it has a custom name.
    private static Component withWeapon(String plain, String named, Component victim, Entity shown,
            @Nullable Entity holder) {
        ItemStack held = holder instanceof LivingEntity living && living.getEquipment() != null
                ? living.getEquipment().getItemInMainHand() : ItemStack.empty();
        Component by = EntityNames.display(shown);
        return !held.isEmpty() && held.hasData(DataComponentTypes.CUSTOM_NAME)
                ? Component.translatable(named, victim, by, held.displayName())
                : Component.translatable(plain, victim, by);
    }
}

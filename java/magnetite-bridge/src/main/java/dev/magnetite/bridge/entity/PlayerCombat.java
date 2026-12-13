package dev.magnetite.bridge.entity;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.server.Text;
import dev.magnetite.bridge.world.StructureTemplates;
import io.papermc.paper.world.damagesource.CombatEntry;
import io.papermc.paper.world.damagesource.CombatTracker;
import io.papermc.paper.world.damagesource.FallLocationType;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import net.kyori.adventure.pointer.Pointers;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.damage.DamageSource;
import org.bukkit.damage.DamageType;
import org.bukkit.entity.Entity;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.jspecify.annotations.Nullable;

/** The combat tracker of a player like CraftCombatTracker, read and changed through op 139. */
final class PlayerCombat implements CombatTracker {

    private static final int COMBAT = 1;
    private static final int COMBAT_SET = 2;
    private static final int COMBAT_ADD = 3;
    private static final int COMBAT_RESET = 4;

    private final MagnetitePlayer player;

    PlayerCombat(MagnetitePlayer player) {
        this.player = player;
    }

    /** The tracker as Rust reports it, with fall index minus one for none. */
    private record State(boolean inCombat, boolean takingDamage, int duration, int lastDamage,
            List<CombatEntry> entries, int fall, String fallNow, String deathMessage) {
    }

    private static HostCall.Result call(Wire.Writer w) {
        HostCall.Result r = StructureTemplates.onServerThread(HostCall.ENTITY_STATE, 0, w.toBytes());
        if (r.code() == Abi.NOT_NOW) {
            throw new IllegalStateException("The combat tracker can only be used on the server thread");
        }
        return r;
    }

    private State state() {
        HostCall.Result r = call(new Wire.Writer().i32(COMBAT).i32(player.getEntityId()));
        if (!r.ok()) {
            return new State(false, false, 0, 0, List.of(), -1, "", Text.toJson(Component.empty()));
        }
        Wire.Reader in = r.reader();
        boolean inCombat = in.i32() != 0;
        boolean taking = in.i32() != 0;
        int duration = in.i32();
        int last = in.i32();
        int n = in.i32();
        List<CombatEntry> entries = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            String kind = in.text();
            int attacker = in.i32();
            float damage = Float.intBitsToFloat(in.i32());
            String fall = in.text();
            float distance = Float.intBitsToFloat(in.i32());
            entries.add(new MagnetiteCombatEntry(source(kind, attacker), damage, MagnetiteCombatEntry.fallLocation(fall),
                    distance));
        }
        int fall = in.i32();
        String now = in.text();
        String message = in.text();
        return new State(inCombat, taking, duration, last, Collections.unmodifiableList(entries), fall, now, message);
    }

    @SuppressWarnings("deprecation")
    private static DamageSource source(String kind, int attacker) {
        NamespacedKey key = NamespacedKey.fromString(kind);
        DamageType type = null;
        try {
            type = key == null ? null : Registry.DAMAGE_TYPE.get(key);
        } catch (RuntimeException e) {
            // Falls back to generic below.
        }
        Entity by = attacker < 0 ? null : entity(attacker);
        return new MagnetiteDamageSource(type == null ? DamageType.GENERIC : type, by, by, null,
                Pointers.empty());
    }

    // An online player or a known entity by id.
    private static @Nullable Entity entity(int id) {
        for (Player p : Bukkit.getOnlinePlayers()) {
            if (p.getEntityId() == id) {
                return p;
            }
        }
        return MagnetiteMob.byId(id);
    }

    private static Wire.Writer entry(Wire.Writer w, CombatEntry e) {
        Preconditions.checkArgument(e != null, "Combat entry cannot be null");
        DamageSource source = e.getDamageSource();
        Entity by = source.getCausingEntity();
        FallLocationType fall = e.getFallLocationType();
        return w.text(source.getDamageType().getKey().toString())
                .i32(by == null ? -1 : by.getEntityId())
                .i32(Float.floatToIntBits(e.getDamage()))
                .text(fall == null ? "" : fall.id())
                .i32(Float.floatToIntBits(e.getFallDistance()));
    }

    @Override
    public LivingEntity getEntity() {
        return player;
    }

    @Override
    public List<CombatEntry> getCombatEntries() {
        return state().entries();
    }

    @Override
    public void setCombatEntries(List<CombatEntry> combatEntries) {
        Preconditions.checkArgument(combatEntries != null, "Combat entries cannot be null");
        Wire.Writer w = new Wire.Writer().i32(COMBAT_SET).i32(player.getEntityId()).i32(combatEntries.size());
        for (CombatEntry e : combatEntries) {
            entry(w, e);
        }
        call(w);
    }

    @Override
    public @Nullable CombatEntry computeMostSignificantFall() {
        State s = state();
        return s.fall() >= 0 && s.fall() < s.entries().size() ? s.entries().get(s.fall()) : null;
    }

    @Override
    public boolean isInCombat() {
        return state().inCombat();
    }

    @Override
    public boolean isTakingDamage() {
        return state().takingDamage();
    }

    @Override
    public int getCombatDuration() {
        return state().duration();
    }

    @Override
    public void addCombatEntry(CombatEntry combatEntry) {
        call(entry(new Wire.Writer().i32(COMBAT_ADD).i32(player.getEntityId()), combatEntry));
    }

    @Override
    public Component getDeathMessage() {
        return Text.fromJson(state().deathMessage());
    }

    @Override
    public void resetCombatState() {
        call(new Wire.Writer().i32(COMBAT_RESET).i32(player.getEntityId()));
    }

    @Override
    public @Nullable FallLocationType calculateFallLocationType() {
        return MagnetiteCombatEntry.fallLocation(state().fallNow());
    }

    @Override
    public int getLastDamageTime() {
        return state().lastDamage();
    }
}

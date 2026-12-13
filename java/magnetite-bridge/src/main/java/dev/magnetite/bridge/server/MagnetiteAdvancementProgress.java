package dev.magnetite.bridge.server;

import dev.magnetite.bridge.entity.PlayerData;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Date;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import org.bukkit.advancement.Advancement;
import org.bukkit.advancement.AdvancementProgress;
import org.bukkit.advancement.AdvancementRequirement;
import org.jspecify.annotations.Nullable;

/** One player progress on one advancement, read live from Rust with awards queued and shown. */
public final class MagnetiteAdvancementProgress implements AdvancementProgress {

    private final int player;
    private final Advancement advancement;
    private final Set<String> awardedNow = new HashSet<>();
    private final Set<String> revokedNow = new HashSet<>();

    /** Wraps the progress of a player. */
    public MagnetiteAdvancementProgress(int player, Advancement advancement) {
        this.player = player;
        this.advancement = advancement;
    }

    // Awarded criteria with their times, with the changes made through this object.
    private synchronized Map<String, Long> awarded() {
        PlayerData.Progress p = PlayerData.progress(player, advancement.getKey().toString());
        Map<String, Long> out = new LinkedHashMap<>(p == null ? Map.of() : p.awarded());
        long now = System.currentTimeMillis();
        for (String c : awardedNow) {
            out.putIfAbsent(c, now);
        }
        out.keySet().removeAll(revokedNow);
        return out;
    }

    @Override
    public Advancement getAdvancement() {
        return advancement;
    }

    @Override
    public boolean isDone() {
        Set<String> have = awarded().keySet();
        List<AdvancementRequirement> groups = advancement.getRequirements().getRequirements();
        if (groups.isEmpty()) {
            return have.containsAll(advancement.getCriteria());
        }
        for (AdvancementRequirement group : groups) {
            if (group.getRequiredCriteria().stream().noneMatch(have::contains)) {
                return false;
            }
        }
        return true;
    }

    @Override
    public synchronized boolean awardCriteria(String criteria) {
        if (!advancement.getCriteria().contains(criteria) || awarded().containsKey(criteria)) {
            return false;
        }
        PlayerData.grant(player, true, advancement.getKey().toString(), criteria);
        revokedNow.remove(criteria);
        awardedNow.add(criteria);
        return true;
    }

    @Override
    public synchronized boolean revokeCriteria(String criteria) {
        if (!awarded().containsKey(criteria)) {
            return false;
        }
        PlayerData.grant(player, false, advancement.getKey().toString(), criteria);
        awardedNow.remove(criteria);
        revokedNow.add(criteria);
        return true;
    }

    @Override
    public @Nullable Date getDateAwarded(String criteria) {
        Long at = awarded().get(criteria);
        return at == null ? null : new Date(at);
    }

    @Override
    public Collection<String> getRemainingCriteria() {
        Set<String> have = awarded().keySet();
        List<String> out = new ArrayList<>();
        for (String c : advancement.getCriteria()) {
            if (!have.contains(c)) {
                out.add(c);
            }
        }
        return out;
    }

    @Override
    public Collection<String> getAwardedCriteria() {
        return new ArrayList<>(awarded().keySet());
    }
}

// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.scoreboard;

import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import net.kyori.adventure.text.format.NamedTextColor;
import org.bukkit.scoreboard.Criteria;
import org.bukkit.scoreboard.RenderType;

/** Scoreboard criteria by name. */
public record CraftCriteria(String name, boolean readOnly, RenderType renderType) implements Criteria {

    private static final Set<String> READ_ONLY = Set.of("health", "food", "air", "armor", "xp", "level");
    private static final Map<String, CraftCriteria> BY_NAME = new ConcurrentHashMap<>();
    /** The criteria that count no statistic. Plugins look this field up by its name. */
    private static final Map<String, CraftCriteria> DEFAULTS = defaults();

    private static Map<String, CraftCriteria> defaults() {
        Map<String, CraftCriteria> out = new LinkedHashMap<>();
        for (String name : List.of("dummy", "trigger", "deathCount", "playerKillCount", "totalKillCount", "health",
                "food", "air", "armor", "xp", "level")) {
            out.put(name, of(name));
        }
        for (String group : List.of("teamkill.", "killedByTeam.")) {
            for (String color : NamedTextColor.NAMES.keys()) {
                out.put(group + color, of(group + color));
            }
        }
        return Collections.unmodifiableMap(out);
    }

    /** Returns the shared criteria of a name. */
    public static CraftCriteria of(String name) {
        return BY_NAME.computeIfAbsent(name, n -> new CraftCriteria(n,
                READ_ONLY.contains(n),
                n.equals("health") ? RenderType.HEARTS : RenderType.INTEGER));
    }

    @Override
    public String getName() {
        return name;
    }

    @Override
    public boolean isReadOnly() {
        return readOnly;
    }

    @Override
    public RenderType getDefaultRenderType() {
        return renderType;
    }
}

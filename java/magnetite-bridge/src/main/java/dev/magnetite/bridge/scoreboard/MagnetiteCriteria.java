package dev.magnetite.bridge.scoreboard;

import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.scoreboard.Criteria;
import org.bukkit.scoreboard.RenderType;

/** Scoreboard criteria by name, with one instance per name so identity checks work. */
public record MagnetiteCriteria(String name, boolean readOnly, RenderType renderType) implements Criteria {

    private static final Set<String> READ_ONLY = Set.of("health", "food", "air", "armor", "xp", "level");
    private static final Map<String, MagnetiteCriteria> BY_NAME = new ConcurrentHashMap<>();

    /** Returns the shared criteria of a name. */
    public static MagnetiteCriteria of(String name) {
        return BY_NAME.computeIfAbsent(name, n -> new MagnetiteCriteria(n,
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

package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.Wire;
import java.util.ArrayList;
import java.util.List;
import org.bukkit.Bukkit;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Player;
import org.bukkit.event.player.PlayerHideEntityEvent;
import org.bukkit.event.player.PlayerShowEntityEvent;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** Which entities every player sees. The server holds the rules. */
final class Visibility {

    private static final int SEES = 0;
    private static final int DEFAULT = 1;
    private static final int SET_DEFAULT = 2;
    private static final int SET = 3;
    private static final int HIDDEN = 4;

    private Visibility() {
    }

    private static HostCall.Result read(Wire.Writer w) {
        return HostCall.ask(HostCall.SIGHT, 0, w.toBytes());
    }

    private static HostCall.Result ask(Wire.Writer w) {
        return HostCall.call(HostCall.SIGHT, 0, w.toBytes());
    }

    static boolean sees(Player viewer, Entity entity) {
        HostCall.Result r = read(new Wire.Writer().i32(SEES).i32(entity.getEntityId()).i32(viewer.getEntityId()));
        return !r.ok() || r.reader().i32() != 0;
    }

    static boolean byDefault(Entity entity) {
        HostCall.Result r = read(new Wire.Writer().i32(DEFAULT).i32(entity.getEntityId()));
        return !r.ok() || r.reader().i32() != 0;
    }

    /** Changes the default and tells plugins which players now see the entity differently. */
    static void setByDefault(Entity entity, boolean visible) {
        HostCall.Result r = ask(new Wire.Writer().i32(SET_DEFAULT).i32(entity.getEntityId()).i32(visible ? 1 : 0));
        if (!r.ok()) {
            return;
        }
        List<Integer> viewers = ids(r.reader());
        for (Player viewer : Bukkit.getOnlinePlayers()) {
            if (viewers.contains(viewer.getEntityId())) {
                tell(viewer, entity, visible);
            }
        }
    }

    /** Shows or hides an entity for one player. */
    static void set(MagnetitePlayer viewer, @Nullable Plugin plugin, Entity entity, boolean visible) {
        if (!viewer.isOnline() || viewer.equals(entity)) {
            return;
        }
        boolean listed = !(entity instanceof Player other) || viewer.isListed(other);
        Wire.Writer w = new Wire.Writer().i32(SET).i32(entity.getEntityId()).i32(viewer.getEntityId());
        HostCall.Result r = ask(w.i32(visible ? 1 : 0).i32(listed ? 1 : 0).text(plugin == null ? "" : plugin.getName()));
        if (r.ok() && r.reader().i32() != 0) {
            tell(viewer, entity, visible);
        }
    }

    /** The entities a player does not see because of plugins. */
    static List<Integer> hidden(Player viewer) {
        HostCall.Result r = read(new Wire.Writer().i32(HIDDEN).i32(viewer.getEntityId()));
        return r.ok() ? ids(r.reader()) : List.of();
    }

    private static List<Integer> ids(Wire.Reader in) {
        int n = in.i32();
        List<Integer> out = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            out.add(in.i32());
        }
        return out;
    }

    private static void tell(Player viewer, Entity entity, boolean visible) {
        if (!ServerThread.isCurrent()) {
            return;
        }
        Bukkit.getPluginManager().callEvent(visible ? new PlayerShowEntityEvent(viewer, entity)
                : new PlayerHideEntityEvent(viewer, entity));
    }
}

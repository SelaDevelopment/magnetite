package dev.magnetite.bridge.map;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.Arrays;
import java.util.Collection;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.Material;
import org.bukkit.entity.Player;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.meta.MapMeta;

/** Draws maps with plugin renderers for the players that see them and sends only changes. */
public final class MapPusher {

    // Ticks between two draws of carried maps.
    private static final int EVERY = 5;
    // Ticks between two draws of maps in item frames, like ServerEntity.
    private static final int FRAMES_EVERY = 10;
    // Server call sub operation that lists item frames holding maps and their viewers.
    private static final int MAP_FRAMES = 10;
    // Last sent picture by map and player, as a hash of colors and cursors.
    private static final Map<Long, Integer> SENT = new ConcurrentHashMap<>();

    private MapPusher() {
    }

    private static int mapId(ItemStack stack) {
        if (stack == null || stack.getType() != Material.FILLED_MAP
                || !(stack.getItemMeta() instanceof MapMeta meta) || !meta.hasMapId()) {
            return -1;
        }
        return meta.getMapId();
    }

    /** Draws and sends custom maps for the players that see them. */
    public static void tick(long tick, Collection<? extends Player> players) {
        boolean carried = tick % EVERY == 0;
        boolean frames = tick % FRAMES_EVERY == 0;
        if (!carried && !frames) {
            return;
        }
        List<MagnetiteMapView> custom = MagnetiteMapView.custom();
        if (custom.isEmpty()) {
            return;
        }
        Map<Integer, MagnetiteMapView> byId = new HashMap<>();
        for (MagnetiteMapView v : custom) {
            byId.put(v.getId(), v);
        }
        Map<Integer, Player> byEntity = new HashMap<>();
        for (Player p : players) {
            byEntity.put(p.getEntityId(), p);
        }
        Map<Player, Set<Integer>> shown = new LinkedHashMap<>();
        if (carried) {
            for (Player p : players) {
                for (ItemStack s : p.getInventory().getContents()) {
                    int id = mapId(s);
                    if (byId.containsKey(id)) {
                        shown.computeIfAbsent(p, k -> new LinkedHashSet<>()).add(id);
                    }
                }
            }
        }
        if (frames && HostCall.available()) {
            Wire.Writer w = new Wire.Writer().i32(MAP_FRAMES).i32(byId.size());
            for (Integer id : byId.keySet()) {
                w.i32(id);
            }
            HostCall.Result r = HostCall.call(HostCall.SERVER, 0, w.toBytes());
            if (r.ok()) {
                for (Map.Entry<Integer, Set<Integer>> e : frameViewers(r.reader()).entrySet()) {
                    Player p = byEntity.get(e.getKey());
                    if (p != null) {
                        shown.computeIfAbsent(p, k -> new LinkedHashSet<>()).addAll(e.getValue());
                    }
                }
            }
        }
        for (Map.Entry<Player, Set<Integer>> e : shown.entrySet()) {
            Player p = e.getKey();
            for (int id : e.getValue()) {
                MagnetiteMapView view = byId.get(id);
                if (view != null) {
                    push(view, p);
                }
            }
        }
    }

    // Renders a map for a player and sends it when the picture changed.
    private static void push(MagnetiteMapView view, Player p) {
        MagnetiteMapView.Rendered r = view.render(p);
        int hash = Arrays.hashCode(r.colors()) * 31 + r.cursors().size();
        long key = (long) view.getId() << 32 | (p.getEntityId() & 0xFFFFFFFFL);
        Integer last = SENT.put(key, hash);
        if (last == null || last != hash) {
            view.send(p.getEntityId(), r, view.scaleId(), view.isLocked());
        }
    }

    /** Reads the item frame answer into the maps each player sees in frames. */
    public static Map<Integer, Set<Integer>> frameViewers(Wire.Reader in) {
        Map<Integer, Set<Integer>> out = new LinkedHashMap<>();
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            in.i32();
            int map = in.i32();
            int viewers = in.i32();
            for (int v = 0; v < viewers; v++) {
                out.computeIfAbsent(in.i32(), k -> new LinkedHashSet<>()).add(map);
            }
        }
        return out;
    }

    /** Forgets a player that left. */
    public static void quit(Player player) {
        int id = player.getEntityId();
        SENT.keySet().removeIf(k -> (int) (long) k == id);
        MagnetiteMapView.forget(player);
    }
}

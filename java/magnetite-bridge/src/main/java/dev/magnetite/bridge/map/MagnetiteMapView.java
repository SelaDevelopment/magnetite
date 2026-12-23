package dev.magnetite.bridge.map;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.VanillaMode;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.server.Text;
import dev.magnetite.bridge.vanilla.SharedMaps;
import java.util.ArrayList;
import java.util.Collections;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.logging.Level;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.craftbukkit.map.CraftMapRenderer;
import org.bukkit.craftbukkit.map.CraftMapView;
import org.bukkit.craftbukkit.map.RenderData;
import org.bukkit.entity.Player;
import org.bukkit.map.MapCanvas;
import org.bukkit.map.MapCursor;
import org.bukkit.map.MapCursorCollection;
import org.bukkit.map.MapRenderer;
import org.bukkit.map.MapView;
import org.jspecify.annotations.Nullable;

/** A map by id over the saved map data in Rust. */
@SuppressWarnings("deprecation")
public final class MagnetiteMapView extends CraftMapView {

    private static final int CREATE = 5;
    private static final int GET = 6;
    private static final int SET = 7;
    private static final int RENDER = 8;
    private static final int DRAW = 34;
    private static final Map<Integer, MagnetiteMapView> VIEWS = new ConcurrentHashMap<>();
    // Shared data costs time in every tick.
    private static volatile boolean sharing;

    private final int id;
    private final List<MapRenderer> renderers = new CopyOnWriteArrayList<>();
    private final Map<MapRenderer, Map<Player, MapCanvasImpl>> canvases =
            Collections.synchronizedMap(new IdentityHashMap<>());
    // The one canvas of each renderer that draws the same for everyone.
    private final Map<MapRenderer, MapCanvasImpl> shared =
            Collections.synchronizedMap(new IdentityHashMap<>());

    private MagnetiteMapView(int id) {
        this.id = id;
        renderers.add(new CraftMapRenderer());
        if (sharing) {
            share();
        }
    }

    /** Gives every map the data that plugins of Minecraft classes draw on. */
    public static void shareAll() {
        if (!sharing && VanillaMode.ready()) {
            sharing = true;
            VIEWS.values().forEach(MagnetiteMapView::share);
        }
    }

    /** Shows the new data of a map that a plugin replaced. */
    public static void replaced(int id) {
        MagnetiteMapView known = VIEWS.get(id);
        if (known != null && sharing) {
            known.share();
        }
    }

    private void share() {
        worldMap = SharedMaps.get(id);
    }

    /** Creates a fresh map in a world. */
    public static @Nullable MagnetiteMapView create(World world) {
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0,
                new Wire.Writer().i32(CREATE).text(world.getKey().toString()).toBytes());
        if (!r.ok()) {
            return null;
        }
        int id = r.reader().i32();
        return VIEWS.computeIfAbsent(id, MagnetiteMapView::new);
    }

    /** The view of a saved map. */
    public static @Nullable MagnetiteMapView get(int id) {
        MagnetiteMapView known = VIEWS.get(id);
        if (known != null) {
            return known;
        }
        if (read(id) == null) {
            return null;
        }
        return VIEWS.computeIfAbsent(id, MagnetiteMapView::new);
    }

    /** Maps with a plugin renderer. */
    public static List<MagnetiteMapView> custom() {
        List<MagnetiteMapView> out = new ArrayList<>();
        for (MagnetiteMapView v : VIEWS.values()) {
            if (v.renderers.size() > 1 || !(v.renderers.isEmpty() || v.renderers.get(0) instanceof CraftMapRenderer)) {
                out.add(v);
            }
        }
        return out;
    }

    // Dimension, center, scale, tracking, unlimited and locked.
    private record Data(String dim, int x, int z, int scale, boolean tracking, boolean unlimited, boolean locked) {
    }

    private static @Nullable Data read(int id) {
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0, new Wire.Writer().i32(GET).i32(id).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        if (in.i32() == 0) {
            return null;
        }
        return new Data(in.text(), in.i32(), in.i32(), in.i32(), in.i32() != 0, in.i32() != 0, in.i32() != 0);
    }

    private Data data() {
        Data d = read(id);
        return d != null ? d : new Data("minecraft:overworld", 0, 0, 3, false, false, false);
    }

    private void set(int field, int value) {
        HostCall.call(HostCall.SERVER, 0, new Wire.Writer().i32(SET).i32(id).i32(field).i32(value).toBytes());
    }

    @Override
    public int getId() {
        return id;
    }

    @Override
    public boolean isVirtual() {
        // Only views without the vanilla renderer are virtual.
        for (MapRenderer r : renderers) {
            if (r instanceof CraftMapRenderer) {
                return false;
            }
        }
        return true;
    }

    @Override
    public Scale getScale() {
        Scale s = Scale.valueOf((byte) data().scale());
        return s == null ? Scale.NORMAL : s;
    }

    @Override
    public void setScale(Scale scale) {
        set(2, scale.getValue());
    }

    @Override
    public int getCenterX() {
        return data().x();
    }

    @Override
    public int getCenterZ() {
        return data().z();
    }

    @Override
    public void setCenterX(int x) {
        set(0, x);
    }

    @Override
    public void setCenterZ(int z) {
        set(1, z);
    }

    @Override
    public @Nullable World getWorld() {
        NamespacedKey key = NamespacedKey.fromString(data().dim());
        return key == null ? null : Bukkit.getWorld(key);
    }

    @Override
    public void setWorld(World world) {
        HostCall.call(HostCall.SERVER, 0, new Wire.Writer().i32(SET).i32(id).i32(6)
                .text(world.getKey().toString()).toBytes());
    }

    @Override
    public List<MapRenderer> getRenderers() {
        return new ArrayList<>(renderers);
    }

    @Override
    public void addRenderer(MapRenderer renderer) {
        if (!renderers.contains(renderer)) {
            renderers.add(renderer);
            canvases.put(renderer, new ConcurrentHashMap<>());
            renderer.initialize(this);
        }
    }

    @Override
    public boolean removeRenderer(@Nullable MapRenderer renderer) {
        if (renderer != null && renderers.remove(renderer)) {
            canvases.remove(renderer);
            shared.remove(renderer);
            return true;
        }
        return false;
    }

    @Override
    public boolean isTrackingPosition() {
        return data().tracking();
    }

    @Override
    public void setTrackingPosition(boolean trackingPosition) {
        set(3, trackingPosition ? 1 : 0);
    }

    @Override
    public boolean isUnlimitedTracking() {
        return data().unlimited();
    }

    @Override
    public void setUnlimitedTracking(boolean unlimited) {
        set(4, unlimited ? 1 : 0);
    }

    @Override
    public boolean isLocked() {
        return data().locked();
    }

    @Override
    public void setLocked(boolean locked) {
        set(5, locked ? 1 : 0);
    }

    /** What a player sees on the map. */
    public record Rendered(byte[] colors, List<MapCursor> cursors) {
    }

    /** Draws the map for a player. */
    public Rendered render(Player player) {
        byte[] buffer = new byte[128 * 128];
        List<MapCursor> cursors = new ArrayList<>();
        for (MapRenderer renderer : renderers) {
            MapCanvasImpl canvas = canvasFor(renderer, player);
            canvas.base(buffer);
            canvas.setCursors(new MapCursorCollection());
            try {
                renderer.render(this, canvas, player);
            } catch (Throwable t) {
                Bukkit.getLogger().log(Level.SEVERE, "Could not render map using renderer "
                        + renderer.getClass().getName(), t);
            }
            byte[] drawn = canvas.buffer();
            // Untouched pixels hold the sentinel.
            for (int i = 0; i < drawn.length; i++) {
                byte c = drawn[i];
                if (c >= 0 || c <= -9) {
                    buffer[i] = c;
                }
            }
            MapCursorCollection mine = canvas.getCursors();
            for (int i = 0; i < mine.size(); i++) {
                cursors.add(mine.getCursor(i));
            }
        }
        return new Rendered(buffer, cursors);
    }

    @Override
    public RenderData render(CraftPlayer player) {
        Rendered drawn = render((Player) player);
        RenderData out = new RenderData();
        out.buffer = drawn.colors();
        out.cursors.addAll(drawn.cursors());
        return out;
    }

    @Override
    protected boolean isContextual() {
        return renderers.stream().anyMatch(MapRenderer::isContextual);
    }

    private MapCanvasImpl canvasFor(MapRenderer renderer, Player player) {
        // A renderer that draws the same for everyone keeps one canvas.
        if (!renderer.isContextual()) {
            return shared.computeIfAbsent(renderer, r -> new MapCanvasImpl(this));
        }
        Map<Player, MapCanvasImpl> byPlayer = canvases.computeIfAbsent(renderer, r -> new ConcurrentHashMap<>());
        return byPlayer.computeIfAbsent(player, p -> new MapCanvasImpl(this));
    }

    /** Forgets the canvases of a player that left. */
    public static void forget(Player player) {
        for (MagnetiteMapView v : VIEWS.values()) {
            synchronized (v.canvases) {
                for (Map<Player, MapCanvasImpl> byPlayer : v.canvases.values()) {
                    byPlayer.remove(player);
                }
            }
        }
    }

    /** Draws the saved colors. */
    public static void drawSaved(MapView map, MapCanvas canvas, byte @Nullable [] others) {
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0,
                new Wire.Writer().i32(RENDER).i32(map.getId()).toBytes());
        if (!r.ok()) {
            return;
        }
        Wire.Reader in = r.reader();
        if (in.i32() == 0) {
            return;
        }
        byte[] saved = in.bytes();
        byte[] colors = others == null ? saved : others;
        for (int i = 0; i < colors.length && i < 128 * 128; i++) {
            canvas.setPixel(i % 128, i / 128, colors[i]);
        }
        MapCursorCollection cursors = new MapCursorCollection();
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            NamespacedKey type = NamespacedKey.fromString(in.text());
            byte x = (byte) in.i32();
            byte y = (byte) in.i32();
            byte rot = (byte) in.i32();
            String name = in.text();
            MapCursor.Type t = type == null ? null : Registry.MAP_DECORATION_TYPE.get(type);
            if (t != null) {
                cursors.addCursor(new MapCursor(x, y, rot, t, true, name.isEmpty() ? null : Text.fromJson(name)));
            }
        }
        canvas.setCursors(cursors);
    }

    /** Sends a rendered map to a player. */
    public boolean send(int player, Rendered rendered, int scale, boolean locked) {
        // Hidden cursors stay off the packet.
        List<MapCursor> shown = new ArrayList<>();
        for (MapCursor c : rendered.cursors()) {
            if (c.isVisible()) {
                shown.add(c);
            }
        }
        Wire.Writer w = new Wire.Writer().i32(player).i32(11).i32(id).i32(scale).i32(locked ? 1 : 0)
                .i32(shown.size());
        for (MapCursor c : shown) {
            Component caption = c.caption();
            w.text(c.getType().getKey().toString()).i32(c.getX()).i32(c.getY()).i32(c.getDirection())
                    .text(caption == null ? "" : Text.toJson(caption));
        }
        w.bytes(rendered.colors());
        return HostCall.call(HostCall.PLAYER_CLIENT, 0, w.toBytes()).ok();
    }

    /** Draws on the saved colors. True when something changed. */
    public boolean draw(int x, int y, int width, int height, byte[] colors) {
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0, new Wire.Writer().i32(DRAW).i32(id)
                .i32(x).i32(y).i32(width).i32(height).bytes(colors).toBytes());
        return r.ok() && r.reader().i32() != 0;
    }

    /** Returns the saved colors. */
    public byte[] colors() {
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0, new Wire.Writer().i32(RENDER).i32(id).toBytes());
        if (r.ok()) {
            Wire.Reader in = r.reader();
            if (in.i32() != 0) {
                return in.bytes();
            }
        }
        return new byte[128 * 128];
    }

    /** The scale id of the saved data. */
    public int scaleId() {
        return data().scale();
    }
}

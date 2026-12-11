package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import java.util.ArrayList;
import java.util.Collection;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import org.bukkit.NamespacedKey;
import org.jspecify.annotations.Nullable;

/** Persistent data, recipe book and advancement progress of a player, saved as BukkitValues. */
public final class PlayerData {

    static final int PDC_GET = 0;
    static final int PDC_SET = 1;
    static final int RECIPES_ADD = 2;
    static final int RECIPES_REMOVE = 3;
    static final int RECIPES = 4;
    static final int ADVANCEMENT = 5;
    static final int AWARD = 6;
    static final int REVOKE = 7;
    static final int ADVANCEMENTS = 8;
    static final int ADVANCEMENT_INFO = 9;

    private PlayerData() {
    }

    private static Wire.Writer request(int id, int op) {
        return new Wire.Writer().i32(id).i32(op);
    }

    private static HostCall.Result call(Wire.Writer w) {
        return HostCall.call(HostCall.PLAYER_DATA, 0, w.toBytes());
    }

    // Persistent data

    /** Builds the persistent data container from saved BukkitValues, writing changes to Rust. */
    public static MagnetitePersistentDataContainer container(int id) {
        MagnetitePersistentDataContainer pdc = new MagnetitePersistentDataContainer();
        HostCall.Result r = call(request(id, PDC_GET));
        if (r.ok()) {
            byte[] bytes = r.reader().bytes();
            if (bytes.length > 0) {
                pdc.copyFrom(MagnetitePersistentDataContainer.fromNbt(Nbt.decodeCompound(bytes)));
            }
        }
        pdc.onChange(() -> call(request(id, PDC_SET).bytes(Nbt.encode(pdc.toNbt()))));
        return pdc;
    }

    // Recipe book

    /** Unlocks or locks recipes, returning how many changed or minus one outside main window. */
    public static int recipes(int id, boolean add, Collection<NamespacedKey> keys) {
        if (keys.isEmpty()) {
            return 0;
        }
        Wire.Writer w = request(id, add ? RECIPES_ADD : RECIPES_REMOVE).i32(keys.size());
        for (NamespacedKey key : keys) {
            w.text(key.toString());
        }
        HostCall.Result r = call(w);
        return r.ok() ? r.reader().i32() : 0;
    }

    /** Lists the recipes a player knows, answered by Rust in the main window only. */
    public static Set<NamespacedKey> discovered(int id) {
        Set<NamespacedKey> out = new LinkedHashSet<>();
        HostCall.Result r = call(request(id, RECIPES));
        if (r.ok()) {
            Wire.Reader in = r.reader();
            int n = in.i32();
            for (int i = 0; i < n; i++) {
                NamespacedKey key = NamespacedKey.fromString(in.text());
                if (key != null) {
                    out.add(key);
                }
            }
        }
        return out;
    }

    // Advancements

    /** Progress of one advancement for a player. */
    public record Progress(boolean done, Map<String, Long> awarded, List<String> remaining) {
    }

    /** Reads the progress of a player, null when unknown or not readable now. */
    public static @Nullable Progress progress(int id, String advancement) {
        HostCall.Result r = call(request(id, ADVANCEMENT).text(advancement));
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        boolean done = in.i32() != 0;
        int n = in.i32();
        Map<String, Long> awarded = new LinkedHashMap<>();
        for (int i = 0; i < n; i++) {
            awarded.put(in.text(), in.i64());
        }
        int m = in.i32();
        List<String> remaining = new ArrayList<>(m);
        for (int i = 0; i < m; i++) {
            remaining.add(in.text());
        }
        return new Progress(done, awarded, remaining);
    }

    /** Awards or revokes a criterion, queued for the main window, empty for every one. */
    public static void grant(int id, boolean award, String advancement, String criterion) {
        call(request(id, award ? AWARD : REVOKE).text(advancement).text(criterion));
    }

    /** Lists the loaded advancements, the generation changing on a data pack reload. */
    public static Map.Entry<Long, List<String>> advancements() {
        HostCall.Result r = call(request(-1, ADVANCEMENTS));
        List<String> out = new ArrayList<>();
        if (!r.ok()) {
            return Map.entry(-1L, out);
        }
        Wire.Reader in = r.reader();
        long generation = in.i64();
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            out.add(in.text());
        }
        return Map.entry(generation, out);
    }

    /** Reads the definition of one advancement, a reader at the parent key or null when unknown. */
    public static Wire.@Nullable Reader advancementInfo(String key) {
        HostCall.Result r = call(request(-1, ADVANCEMENT_INFO).text(key));
        return r.ok() ? r.reader() : null;
    }
}

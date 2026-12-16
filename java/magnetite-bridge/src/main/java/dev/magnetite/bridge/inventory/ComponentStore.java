package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** Item components through the item host call. */
final class ComponentStore {

    private static final int COMPONENT_TYPES = 9;
    private static final int COMPONENTS = 10;
    private static final int PATCH = 11;
    private static final int PROTOTYPE = 12;
    private static final int STACKS_TO_NBT = 13;
    private static final int NBT_TO_STACKS = 14;

    /** Sets a value. */
    static final int SET = 0;
    /** Removes a component. */
    static final int UNSET = 1;
    /** Drops the patch entry so the item default shows again. */
    static final int RESET = 2;

    private static final Map<String, Map<String, Object>> PROTOTYPES = new ConcurrentHashMap<>();

    private ComponentStore() {
    }

    /** The components of one stack. */
    record Snapshot(Map<String, Object> shown, Set<String> patched, Set<String> removed) {
        static final Snapshot EMPTY = new Snapshot(Map.of(), Set.of(), Set.of());

        /** Tells whether the patch has an entry for a type. */
        boolean overridden(String name) {
            return patched.contains(name) || removed.contains(name);
        }
    }

    /** One component change. */
    record Change(int kind, String name, @Nullable Object nbt) {
    }

    private static Wire.Reader call(Wire.Writer w) {
        HostCall.Result r = HostCall.call(HostCall.ITEM, 0, w.toBytes());
        if (!r.ok()) {
            throw new IllegalArgumentException("Rust refused the item component call");
        }
        return r.reader();
    }

    /** Tells whether Rust answers component calls. */
    static boolean available() {
        try {
            return HostCall.available();
        } catch (IllegalStateException unbound) {
            // No native table is bound yet.
            return false;
        }
    }

    /** Every vanilla component type with whether it is saved. */
    static Map<String, Boolean> types() {
        Map<String, Boolean> out = new LinkedHashMap<>();
        if (!available()) {
            return out;
        }
        Wire.Reader in = call(new Wire.Writer().i32(COMPONENT_TYPES));
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            String name = in.text();
            out.put(name, in.i32() != 0);
        }
        return out;
    }

    /** Reads the components of a stack. */
    static Snapshot read(byte[] codec) {
        if (codec.length == 0 || !available()) {
            return Snapshot.EMPTY;
        }
        Wire.Reader in = call(new Wire.Writer().i32(COMPONENTS).bytes(codec));
        int n = in.i32();
        Map<String, Object> shown = new LinkedHashMap<>();
        Set<String> patched = new LinkedHashSet<>();
        for (int i = 0; i < n; i++) {
            String name = in.text();
            boolean fromPatch = in.i32() != 0;
            shown.put(name, Nbt.decode(in.bytes()));
            if (fromPatch) {
                patched.add(name);
            }
        }
        int m = in.i32();
        Set<String> removed = new LinkedHashSet<>();
        for (int i = 0; i < m; i++) {
            removed.add(in.text());
        }
        return new Snapshot(Collections.unmodifiableMap(shown), Collections.unmodifiableSet(patched),
                Collections.unmodifiableSet(removed));
    }

    /** Applies component changes to a stack. */
    static byte[] patch(byte[] codec, List<Change> changes) {
        Wire.Writer w = new Wire.Writer().i32(PATCH).bytes(codec).i32(changes.size());
        for (Change c : changes) {
            w.i32(c.kind()).text(c.name());
            if (c.kind() == SET) {
                w.bytes(Nbt.encode(Objects.requireNonNull(c.nbt(), "value")));
            }
        }
        return call(w).bytes();
    }

    /** The default components of an item type. */
    static Map<String, Object> prototype(String item) {
        if (!available()) {
            return Map.of();
        }
        return PROTOTYPES.computeIfAbsent(item, key -> {
            Wire.Reader in = call(new Wire.Writer().i32(PROTOTYPE).text(key));
            int n = in.i32();
            Map<String, Object> out = new LinkedHashMap<>();
            for (int i = 0; i < n; i++) {
                String name = in.text();
                out.put(name, Nbt.decode(in.bytes()));
            }
            return Collections.unmodifiableMap(out);
        });
    }

    /** The saved forms of stacks. */
    static List<@Nullable Object> templates(List<? extends @Nullable ItemStack> stacks) {
        List<@Nullable Object> out = toNbt(stacks);
        for (Object item : out) {
            if (item instanceof Map<?, ?> held) {
                held.remove("count", 1);
            }
        }
        return out;
    }

    /** Writes stacks in the form of a saved inventory. */
    static List<@Nullable Object> toNbt(List<? extends @Nullable ItemStack> stacks) {
        List<@Nullable Object> out = new ArrayList<>(stacks.size());
        if (stacks.isEmpty()) {
            return out;
        }
        Wire.Writer w = new Wire.Writer().i32(STACKS_TO_NBT).i32(stacks.size());
        for (ItemStack s : stacks) {
            w.bytes(ItemCodec.encode(s));
        }
        Wire.Reader in = call(w);
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            byte[] bytes = in.bytes();
            out.add(bytes.length == 0 ? null : Nbt.decode(bytes));
        }
        return out;
    }

    /** Stacks from their saved forms. */
    static List<@Nullable ItemStack> fromNbt(List<?> tags) {
        List<@Nullable ItemStack> out = new ArrayList<>(tags.size());
        if (tags.isEmpty()) {
            return out;
        }
        Wire.Writer w = new Wire.Writer().i32(NBT_TO_STACKS).i32(tags.size());
        for (Object t : tags) {
            w.bytes(t == null ? new byte[0] : Nbt.encode(t));
        }
        Wire.Reader in = call(w);
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            out.add(ItemCodec.decode(in.bytes()));
        }
        return out;
    }
}

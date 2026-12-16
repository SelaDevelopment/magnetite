package dev.magnetite.bridge.world;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.inventory.ItemCodec;
import io.papermc.paper.loot.LootContextKey;
import io.papermc.paper.loot.LootContextKeys;
import io.papermc.paper.math.Position;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.Collection;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Random;
import java.util.Set;
import java.util.stream.Collectors;
import org.bukkit.Bukkit;
import org.bukkit.NamespacedKey;
import org.bukkit.block.TileState;
import org.bukkit.block.data.BlockData;
import org.bukkit.damage.DamageSource;
import org.bukkit.entity.Entity;
import org.bukkit.event.world.LootGenerateEvent;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.ItemStack;
import org.bukkit.loot.LootContext;
import org.bukkit.loot.LootTable;
import org.jspecify.annotations.Nullable;

/** A loot table known by its key. */
public record KeyLootTable(NamespacedKey key) implements LootTable {

    // Sub operations of the loot host call.
    static final int ROLL = 0;
    static final int PLACE = 1;
    static final int KEYS = 2;
    static final int DRAW = 3;
    static final int KNOWN = 4;

    // Status of the keys sub operation when the build lacks the extracted sets.
    private static final int NO_DATA = -3;

    // Every key the API exposes.
    private static final Map<String, LootContextKey> EXPOSED = exposed();

    // The keys of the param set of a table.
    private record ParamSet(List<String> required, List<String> allowed) {
    }

    private static Map<String, LootContextKey> exposed() {
        Map<String, LootContextKey> out = new HashMap<>();
        for (Field f : LootContextKeys.class.getFields()) {
            if (Modifier.isStatic(f.getModifiers()) && LootContextKey.class.isAssignableFrom(f.getType())) {
                try {
                    LootContextKey key = (LootContextKey) f.get(null);
                    out.put(key.key().asString(), key);
                } catch (IllegalAccessException e) {
                    throw new ExceptionInInitializerError(e);
                }
            }
        }
        return Map.copyOf(out);
    }

    @Override
    public NamespacedKey getKey() {
        return key;
    }

    @Override
    public Collection<ItemStack> populateLoot(LootContext context) {
        Preconditions.checkArgument(context != null, "context cannot be null");
        List<ItemStack> out = roll(allowed(context));
        out.removeIf(ItemStack::isEmpty);
        return out;
    }

    @Override
    public void fillInventory(Inventory inventory, LootContext context) {
        Preconditions.checkArgument(inventory != null, "inventory cannot be null");
        Preconditions.checkArgument(context != null, "context cannot be null");
        LootContext given = allowed(context);
        Random random = context.getRandom();
        LootContext shown = given.toBuilder()
                .withRandom(random == null ? new LootRandom(key, 0) : new LootRandom(random)).build();
        // Paper fires this between the roll and the placement.
        LootGenerateEvent event = new LootGenerateEvent(context.getWorld(), given.get(LootContextKeys.THIS_ENTITY),
                inventory.getHolder(), this, shown, roll(given), true);
        Bukkit.getPluginManager().callEvent(event);
        if (event.isCancelled()) {
            return;
        }
        List<Integer> free = new ArrayList<>();
        for (int i = 0; i < inventory.getSize(); i++) {
            ItemStack s = inventory.getItem(i);
            if (s == null || s.isEmpty()) {
                free.add(i);
            }
        }
        Wire.Reader in = read(LootRandom.rolling(random, address -> {
            Wire.Writer w = new Wire.Writer().text(key.toString()).i32(PLACE).i64(address).i32(free.size());
            for (int slot : free) {
                w.i32(slot);
            }
            items(w, event.getLoot());
            return HostCall.call(HostCall.LOOT, 0, w.toBytes());
        }));
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            int slot = in.i32();
            inventory.setItem(slot, ItemCodec.decode(in.bytes()));
        }
    }

    /** Writes a count and the bytes of each stack. */
    public static Wire.Writer items(Wire.Writer w, List<ItemStack> stacks) {
        w.i32(stacks.size());
        for (ItemStack s : stacks) {
            w.bytes(ItemCodec.encode(s));
        }
        return w;
    }

    // The context without the keys the table does not take.
    private LootContext allowed(LootContext context) {
        ParamSet set = paramSet();
        LootContext.Builder out = context.toBuilder();
        for (LootContextKey k : context.keySet()) {
            if (!set.allowed().contains(k.key().asString())) {
                out.without(k);
            }
        }
        List<String> missing = set.required().stream().filter(id -> !has(context, id)).toList();
        if (!missing.isEmpty()) {
            throw new IllegalArgumentException("Missing required parameters: "
                    + missing.stream().map(id -> "<parameter " + id + ">").toList());
        }
        return out.build();
    }

    private static boolean has(LootContext context, String id) {
        LootContextKey k = EXPOSED.get(id);
        return k != null && context.has(k);
    }

    // Rolls the table in Rust and returns every stack.
    private List<ItemStack> roll(LootContext context) {
        int world = context.getWorld() instanceof MagnetiteWorld mw ? mw.rustId() : 0;
        Wire.Reader in = read(LootRandom.rolling(context.getRandom(), address -> {
            Wire.Writer w = new Wire.Writer().text(key.toString()).i32(ROLL).i64(address);
            write(w, context);
            return HostCall.call(HostCall.LOOT, world, w.toBytes());
        }));
        int n = in.i32();
        List<ItemStack> out = new ArrayList<>(Math.max(n, 0));
        for (int i = 0; i < n; i++) {
            ItemStack s = ItemCodec.decode(in.bytes());
            out.add(s == null ? ItemStack.empty() : s);
        }
        return out;
    }

    private Wire.Reader read(HostCall.Result r) {
        if (!r.ok()) {
            throw new IllegalStateException("The loot table " + key + " could not be rolled, status " + r.code());
        }
        return r.reader();
    }

    // Every context key in the order Rust reads them.
    private static void write(Wire.Writer w, LootContext context) {
        Position origin = context.get(LootContextKeys.ORIGIN);
        if (flag(w, origin)) {
            dbl(dbl(dbl(w, origin.x()), origin.y()), origin.z());
        }
        entity(w, context.get(LootContextKeys.THIS_ENTITY));
        entity(w, context.get(LootContextKeys.ATTACKING_ENTITY));
        entity(w, context.get(LootContextKeys.DIRECT_ATTACKING_ENTITY));
        entity(w, context.get(LootContextKeys.LAST_DAMAGE_PLAYER));
        entity(w, context.get(LootContextKeys.TARGET_ENTITY));
        entity(w, context.get(LootContextKeys.INTERACTING_ENTITY));
        DamageSource damage = context.get(LootContextKeys.DAMAGE_SOURCE);
        if (flag(w, damage)) {
            w.text(damage.getDamageType().getKey().toString());
            entity(w, damage.getCausingEntity());
            entity(w, damage.getDirectEntity());
        }
        dbl(w, context.getLuck());
        ItemStack tool = context.get(LootContextKeys.TOOL);
        if (flag(w, tool)) {
            w.bytes(ItemCodec.encode(tool));
        }
        BlockData data = context.get(LootContextKeys.BLOCK_DATA);
        w.i32(data == null ? -1 : StateBlockData.stateOf(data));
        TileState tile = context.get(LootContextKeys.BLOCK_ENTITY);
        TileSnapshot held = tile == null ? null : TileSnapshot.of(tile);
        if (flag(w, held)) {
            w.text(held.kind()).bytes(held.nbt()).i32(tile.getX()).i32(tile.getY()).i32(tile.getZ());
        }
        Float radius = context.get(LootContextKeys.EXPLOSION_RADIUS);
        if (flag(w, radius)) {
            dbl(w, radius);
        }
        Integer level = context.get(LootContextKeys.ENCHANTMENT_LEVEL);
        if (flag(w, level)) {
            w.i32(level);
        }
        Boolean active = context.get(LootContextKeys.ENCHANTMENT_ACTIVE);
        w.i32(active == null ? -1 : active ? 1 : 0);
        w.i32(context.has(LootContextKeys.ADDITIONAL_COST_COMPONENT_ALLOWED) ? 1 : 0);
    }

    private static boolean flag(Wire.Writer w, @Nullable Object value) {
        w.i32(value == null ? 0 : 1);
        return value != null;
    }

    private static Wire.Writer dbl(Wire.Writer w, double v) {
        return w.i64(Double.doubleToLongBits(v));
    }

    // The id and type of an entity.
    private static void entity(Wire.Writer w, @Nullable Entity e) {
        w.i32(e == null ? -1 : e.getEntityId());
        if (e != null) {
            w.text(e.getType().getKey().toString());
        }
    }

    /** Returns the table unless the server has no such table. */
    public static @Nullable LootTable find(NamespacedKey key) {
        HostCall.Result r = HostCall.call(HostCall.LOOT, 0,
                new Wire.Writer().text(key.toString()).i32(KNOWN).toBytes());
        return r.ok() && r.reader().i32() == 0 ? null : new KeyLootTable(key);
    }

    private ParamSet paramSet() {
        HostCall.Result r = HostCall.call(HostCall.LOOT, 0, new Wire.Writer().text(key.toString()).i32(KEYS).toBytes());
        if (!r.ok()) {
            throw new IllegalStateException("The loot context keys of " + key + " are unknown, status " + r.code()
                    + (r.code() == NO_DATA ? ", the server was built without extracted loot context sets" : ""));
        }
        Wire.Reader in = r.reader();
        in.text();
        return new ParamSet(names(in), names(in));
    }

    private static List<String> names(Wire.Reader in) {
        int n = in.i32();
        List<String> out = new ArrayList<>(Math.max(n, 0));
        for (int i = 0; i < n; i++) {
            out.add(in.text());
        }
        return out;
    }

    // Keys the API does not expose.
    private static Set<LootContextKey> exposed(List<String> ids) {
        return ids.stream().map(EXPOSED::get).filter(Objects::nonNull).collect(Collectors.toUnmodifiableSet());
    }

    @Override
    public Set<LootContextKey> requiredContextKeys() {
        return exposed(paramSet().required());
    }

    @Override
    public Set<LootContextKey> allowedContextKeys() {
        return exposed(paramSet().allowed());
    }

    @Override
    public boolean isValidContext(LootContext context) {
        Preconditions.checkArgument(context != null, "context cannot be null");
        return paramSet().required().stream().allMatch(id -> has(context, id));
    }

    @Override
    public boolean equals(@Nullable Object o) {
        return o instanceof LootTable t && t.getKey().equals(key);
    }

    @Override
    public int hashCode() {
        return key.hashCode();
    }

    @Override
    public String toString() {
        return key.toString();
    }
}

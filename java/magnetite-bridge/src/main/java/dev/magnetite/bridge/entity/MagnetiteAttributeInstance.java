package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.Objects;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicInteger;
import net.kyori.adventure.key.Key;
import org.bukkit.NamespacedKey;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeInstance;
import org.bukkit.attribute.AttributeModifier;
import org.bukkit.inventory.EquipmentSlotGroup;
import org.jspecify.annotations.Nullable;

/** One entity attribute. */
public final class MagnetiteAttributeInstance implements AttributeInstance {

    /** Base value, final value and modifiers as Rust sends them. */
    record State(double base, double value, List<AttributeModifier> modifiers) {

        static @Nullable State read(Wire.Reader in) {
            if (in.i32() == 0) {
                return null;
            }
            double base = EntityState.dbl(in);
            double value = EntityState.dbl(in);
            int n = in.i32();
            List<AttributeModifier> mods = new ArrayList<>(n);
            for (int i = 0; i < n; i++) {
                NamespacedKey key = NamespacedKey.fromString(in.text());
                double amount = EntityState.dbl(in);
                int op = in.i32();
                if (key != null) {
                    mods.add(new AttributeModifier(key, amount, operation(op), EquipmentSlotGroup.ANY));
                }
            }
            return new State(base, value, List.copyOf(mods));
        }
    }

    // Counts the writes of every instance.
    private static final AtomicInteger WRITES = new AtomicInteger();

    private final int id;
    private final Attribute attribute;
    private State state;
    private long readTick;
    private int readWrites;

    MagnetiteAttributeInstance(int id, Attribute attribute, State first) {
        this.id = id;
        this.attribute = attribute;
        this.state = first;
        this.readTick = Native.currentTick();
        this.readWrites = WRITES.get();
    }

    /** Maps a vanilla operation id to the Bukkit operation. */
    static AttributeModifier.Operation operation(int op) {
        return switch (op) {
            case 1 -> AttributeModifier.Operation.ADD_SCALAR;
            case 2 -> AttributeModifier.Operation.MULTIPLY_SCALAR_1;
            default -> AttributeModifier.Operation.ADD_NUMBER;
        };
    }

    /** Maps a Bukkit operation to the vanilla id. */
    static int operationId(AttributeModifier.Operation op) {
        return switch (op) {
            case ADD_NUMBER -> 0;
            case ADD_SCALAR -> 1;
            case MULTIPLY_SCALAR_1 -> 2;
        };
    }

    private synchronized State state() {
        long tick = Native.currentTick();
        int writes = WRITES.get();
        if (tick != readTick || writes != readWrites) {
            State fresh = EntityState.attributeState(id, attribute);
            if (fresh != null) {
                state = fresh;
            }
            readTick = tick;
            readWrites = writes;
        }
        return state;
    }

    private static void stale() {
        WRITES.incrementAndGet();
    }

    private String name() {
        return attribute.getKey().toString();
    }

    @Override
    public Attribute getAttribute() {
        return attribute;
    }

    @Override
    public double getBaseValue() {
        return state().base();
    }

    @Override
    public void setBaseValue(double value) {
        EntityState.call(EntityState.dbl(EntityState.request(id, EntityState.ATTRIBUTE_BASE).text(name()), value));
        stale();
    }

    @Override
    public Collection<AttributeModifier> getModifiers() {
        return new ArrayList<>(state().modifiers());
    }

    @Override
    public @Nullable AttributeModifier getModifier(Key key) {
        for (AttributeModifier m : state().modifiers()) {
            if (m.getKey().equals(key)) {
                return m;
            }
        }
        return null;
    }

    @Override
    public void removeModifier(Key key) {
        EntityState.call(EntityState.request(id, EntityState.MODIFIER_REMOVE).text(name()).text(key.asString()));
        stale();
    }

    @Override
    @Deprecated(forRemoval = true, since = "1.21")
    @SuppressWarnings("removal")
    public @Nullable AttributeModifier getModifier(UUID uuid) {
        return getModifier(NamespacedKey.minecraft(uuid.toString()));
    }

    @Override
    @Deprecated(forRemoval = true, since = "1.21")
    @SuppressWarnings("removal")
    public void removeModifier(UUID uuid) {
        removeModifier(NamespacedKey.minecraft(uuid.toString()));
    }

    @Override
    public void addModifier(AttributeModifier modifier) {
        add(modifier, false);
    }

    @Override
    public void addTransientModifier(AttributeModifier modifier) {
        add(modifier, true);
    }

    /** Writes the modifier add request. */
    static Wire.Writer addRequest(int id, String attribute, AttributeModifier modifier, boolean transientOnly) {
        Wire.Writer w = EntityState.request(id, EntityState.MODIFIER_ADD).text(attribute)
                .text(modifier.getKey().toString());
        return EntityState.dbl(w, modifier.getAmount()).i32(operationId(modifier.getOperation()))
                .i32(transientOnly ? 1 : 0);
    }

    // Permanent modifiers stay in the player data.
    private void add(AttributeModifier modifier, boolean transientOnly) {
        if (getModifier(modifier.getKey()) != null) {
            throw new IllegalArgumentException("Modifier is already applied on this attribute!");
        }
        EntityState.call(addRequest(id, name(), modifier, transientOnly));
        stale();
    }

    @Override
    public void removeModifier(AttributeModifier modifier) {
        removeModifier(modifier.getKey());
    }

    @Override
    public double getValue() {
        return state().value();
    }

    @Override
    @Deprecated(since = "26.1")
    public double getDefaultValue() {
        return attribute.getDefaultValue();
    }

    @Override
    public boolean equals(Object obj) {
        return obj instanceof MagnetiteAttributeInstance other && other.id == id
                && other.attribute.equals(attribute);
    }

    @Override
    public int hashCode() {
        return Objects.hash(id, attribute);
    }

    @Override
    public String toString() {
        return "MagnetiteAttributeInstance{" + id + " " + name() + "}";
    }
}

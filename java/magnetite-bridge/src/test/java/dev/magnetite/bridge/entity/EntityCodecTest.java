package dev.magnetite.bridge.entity;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;

import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import java.util.List;
import java.util.concurrent.atomic.AtomicInteger;
import org.bukkit.NamespacedKey;
import org.bukkit.attribute.AttributeModifier;
import org.bukkit.inventory.EquipmentSlotGroup;
import org.bukkit.persistence.PersistentDataContainer;
import org.bukkit.persistence.PersistentDataType;
import org.junit.jupiter.api.Test;

/** Checks the attribute records and the persistent data a player saves. */
class EntityCodecTest {

    @Test
    void attributeStateReadsBaseValueAndModifiers() {
        Wire.Writer w = new Wire.Writer().i32(1);
        EntityState.dbl(w, 20);
        EntityState.dbl(w, 45);
        w.i32(2).text("papertest:boost");
        EntityState.dbl(w, 0.5).i32(1);
        w.text("minecraft:effect.speed");
        EntityState.dbl(w, 0.2).i32(2);
        MagnetiteAttributeInstance.State s = MagnetiteAttributeInstance.State.read(new Wire.Reader(w.toBytes()));
        assertNotNull(s);
        assertEquals(20, s.base());
        assertEquals(45, s.value());
        assertEquals(2, s.modifiers().size());
        AttributeModifier boost = s.modifiers().get(0);
        assertEquals(new NamespacedKey("papertest", "boost"), boost.getKey());
        assertEquals(AttributeModifier.Operation.ADD_SCALAR, boost.getOperation());
        assertEquals(AttributeModifier.Operation.MULTIPLY_SCALAR_1, s.modifiers().get(1).getOperation());
        assertNull(MagnetiteAttributeInstance.State.read(new Wire.Reader(new Wire.Writer().i32(0).toBytes())));
        for (AttributeModifier.Operation op : AttributeModifier.Operation.values()) {
            assertEquals(op, MagnetiteAttributeInstance.operation(MagnetiteAttributeInstance.operationId(op)));
        }
    }

    @Test
    void modifierAddsMarkTransientOnesForThePlayerData() {
        AttributeModifier boost = new AttributeModifier(new NamespacedKey("papertest", "boost"), 4,
                AttributeModifier.Operation.ADD_SCALAR, EquipmentSlotGroup.ANY);
        for (boolean transientOnly : new boolean[] {false, true}) {
            byte[] bytes = MagnetiteAttributeInstance.addRequest(12, "minecraft:max_health", boost, transientOnly)
                    .toBytes();
            Wire.Reader r = new Wire.Reader(bytes);
            assertEquals(12, r.i32());
            assertEquals(EntityState.MODIFIER_ADD, r.i32());
            assertEquals("minecraft:max_health", r.text());
            assertEquals("papertest:boost", r.text());
            assertEquals(4, EntityState.dbl(r));
            assertEquals(1, r.i32());
            assertEquals(transientOnly ? 1 : 0, r.i32(), "the trailing flag tells Rust to leave it out of the save");
        }
    }

    @Test
    void persistentDataWritesThroughAndKeepsListsAndNesting() {
        MagnetitePersistentDataContainer pdc = new MagnetitePersistentDataContainer();
        AtomicInteger writes = new AtomicInteger();
        pdc.onChange(writes::incrementAndGet);
        NamespacedKey visits = new NamespacedKey("test", "visits");
        NamespacedKey names = new NamespacedKey("test", "names");
        NamespacedKey nested = new NamespacedKey("test", "nested");
        pdc.set(visits, PersistentDataType.INTEGER, 42);
        pdc.set(names, PersistentDataType.LIST.strings(), List.of("a", "b"));
        PersistentDataContainer inner = pdc.getAdapterContext().newPersistentDataContainer();
        inner.set(visits, PersistentDataType.STRING, "deep");
        pdc.set(nested, PersistentDataType.TAG_CONTAINER, inner);
        assertEquals(3, writes.get());
        pdc.remove(new NamespacedKey("test", "absent"));
        assertEquals(3, writes.get(), "removing nothing writes nothing");

        // The saved form is the BukkitValues compound, read back after a rejoin.
        byte[] saved = Nbt.encode(pdc.toNbt());
        MagnetitePersistentDataContainer back = MagnetitePersistentDataContainer.fromNbt(Nbt.decodeCompound(saved));
        assertEquals(42, back.get(visits, PersistentDataType.INTEGER));
        assertEquals(List.of("a", "b"), back.get(names, PersistentDataType.LIST.strings()));
        PersistentDataContainer deep = back.get(nested, PersistentDataType.TAG_CONTAINER);
        assertNotNull(deep);
        assertEquals("deep", deep.get(visits, PersistentDataType.STRING));

        MagnetitePersistentDataContainer target = new MagnetitePersistentDataContainer();
        AtomicInteger copies = new AtomicInteger();
        target.onChange(copies::incrementAndGet);
        back.copyTo(target, true);
        assertEquals(1, copies.get(), "a copy into a saved container writes it once");
    }
}

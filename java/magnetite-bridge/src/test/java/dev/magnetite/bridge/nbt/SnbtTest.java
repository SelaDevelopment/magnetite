package dev.magnetite.bridge.nbt;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.Arrays;
import java.util.List;
import java.util.Map;
import org.junit.jupiter.api.Test;

/** The text form of NBT and lists of several types. */
class SnbtTest {

    private static Map<String, Object> sample() {
        Map<String, Object> tag = Nbt.compound();
        tag.put("b", (byte) 1);
        tag.put("minecraft:a", 2.5F);
        tag.put("list", List.of(1, 2));
        return tag;
    }

    @Test
    void keysAreSortedAndQuotedWhenNeeded() {
        assertEquals("{b:1b,list:[1,2],\"minecraft:a\":2.5f}", Snbt.compact(sample()));
        assertEquals("{b: 1b, list: [1, 2], \"minecraft:a\": 2.5f}", Snbt.spaced(sample()));
        assertEquals("\"plain\"", Snbt.quote("plain"));
        assertEquals("'say \"hi\"'", Snbt.quote("say \"hi\""));
    }

    @Test
    void mixedListsKeepTheirValues() {
        List<Object> mixed = List.of("one", Map.of("translate", "two"), 3);
        assertEquals(mixed, Nbt.decode(Nbt.encode(mixed)));
        List<Object> alike = List.of("one", "two");
        assertEquals(alike, Nbt.decode(Nbt.encode(alike)));
    }

    @Test
    void filesKeepTheirContent() {
        Map<String, Object> tag = sample();
        assertTrue(Nbt.same(tag, Nbt.decompress(Nbt.compress(tag))));
        assertTrue(Nbt.same(tag, Nbt.decodeFile(Nbt.encodeFile(tag))));
        assertArrayEquals(new byte[] {10, 0, 0}, Arrays.copyOf(Nbt.encodeFile(tag), 3));
        assertNotEquals(Nbt.hash(tag), Nbt.hash(Nbt.compound()));
    }
}

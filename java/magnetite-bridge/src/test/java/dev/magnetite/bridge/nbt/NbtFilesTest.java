package dev.magnetite.bridge.nbt;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Map;
import java.util.zip.GZIPInputStream;
import org.junit.jupiter.api.Test;

/** The gzip file form of NBT that entity bytes and structure files use. */
class NbtFilesTest {

    private static byte[] sample() {
        Map<String, Object> tag = Nbt.compound();
        tag.put("id", "minecraft:zombie");
        tag.put("Pos", List.of(1.5, 64.0, -2.5));
        tag.put("UUID", new int[] {1, 2, 3, 4});
        tag.put("DataVersion", 5023);
        return Nbt.encode(tag);
    }

    @Test
    void filesCarryANamedRootLikeNbtIo() throws IOException {
        byte[] gz = NbtFiles.compress(sample());
        assertEquals(0x1f, gz[0] & 0xff);
        assertEquals(0x8b, gz[1] & 0xff);
        try (DataInputStream in = new DataInputStream(new GZIPInputStream(new ByteArrayInputStream(gz)))) {
            assertEquals(10, in.readUnsignedByte());
            assertEquals(0, in.readUnsignedShort());
        }
    }

    @Test
    void bytesRoundTripThroughTheFileForm() throws IOException {
        byte[] network = sample();
        assertArrayEquals(network, NbtFiles.decompress(NbtFiles.compress(network)));
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        NbtFiles.writeCompressed(network, out);
        Map<String, Object> back = Nbt.decodeCompound(NbtFiles.readCompressed(new ByteArrayInputStream(out.toByteArray())));
        assertEquals("minecraft:zombie", back.get("id"));
        assertEquals(5023, back.get("DataVersion"));
    }

    @Test
    void textsKeepEveryCharacter() throws IOException {
        for (String text : List.of("", "plain", "h\u00e9llo", "\u65e5\u672c", "\uD83E\uDD80 crab", "nul\0", "half \uD83E")) {
            byte[] bytes = Nbt.encode(Map.of(text, text));
            assertEquals(Map.of(text, text), Nbt.decode(bytes));
            try (DataInputStream in = new DataInputStream(new ByteArrayInputStream(bytes))) {
                in.skipNBytes(2);
                assertEquals(text, in.readUTF(), "the form that saved files hold");
            }
        }
    }

    @Test
    void aTextThatIsTooLongLeavesTheRestAlone() {
        Map<String, Object> tag = Nbt.compound();
        tag.put("long", "\u65e5".repeat(30_000));
        tag.put("kept", "x".repeat(65_535));
        Map<String, Object> back = Nbt.decodeCompound(Nbt.encode(tag));
        assertEquals("", back.get("long"));
        assertEquals(tag.get("kept"), back.get("kept"));
    }

    @Test
    void brokenLengthsAndDepthsAreRefused() {
        for (byte type : new byte[] {7, 11, 12}) {
            byte[] huge = {type, 0x7f, (byte) 0xff, (byte) 0xff, (byte) 0xff};
            assertThrows(IllegalArgumentException.class, () -> Nbt.decode(huge));
            byte[] negative = {type, (byte) 0xff, (byte) 0xff, (byte) 0xff, (byte) 0xff};
            assertThrows(IllegalArgumentException.class, () -> Nbt.decode(negative));
        }
        byte[] deep = new byte[1 + 5 * 100_000];
        // Lists of one list each.
        deep[0] = 9;
        for (int i = 1; i < deep.length; i += 5) {
            deep[i] = 9;
            deep[i + 4] = 1;
        }
        assertThrows(IllegalArgumentException.class, () -> Nbt.decode(deep));
    }

    @Test
    void wideCharactersInPlainUtf8StillRead() {
        String text = "a\uD83D\uDE00\u00E9";
        byte[] saved = Nbt.encode(Map.of("k", text));
        byte[] wide = text.getBytes(StandardCharsets.UTF_8);
        // The text ends one byte before the end of the data.
        int old = new String(saved, StandardCharsets.ISO_8859_1).indexOf("k") + 1;
        ByteBuffer plain = ByteBuffer.allocate(old + Short.BYTES + wide.length + 1);
        plain.put(saved, 0, old).putShort((short) wide.length).put(wide).put((byte) 0);
        assertEquals(Map.of("k", text), Nbt.decode(plain.array()));
        plain.put(old + Short.BYTES + 1, (byte) 0xFF);
        assertThrows(IllegalArgumentException.class, () -> Nbt.decode(plain.array()));
    }

    @Test
    void plainBytesAreNoFile() {
        assertThrows(IOException.class, () -> NbtFiles.decompress(sample()));
        assertThrows(IllegalArgumentException.class, () -> NbtFiles.compress(Nbt.encode(List.of(1, 2))));
    }
}

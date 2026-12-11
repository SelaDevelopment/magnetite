package dev.magnetite.bridge.nbt;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.IOException;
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
    void plainBytesAreNoFile() {
        assertThrows(IOException.class, () -> NbtFiles.decompress(sample()));
        assertThrows(IllegalArgumentException.class, () -> NbtFiles.compress(Nbt.encode(List.of(1, 2))));
    }
}

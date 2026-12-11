package dev.magnetite.api.packet;

import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.UUID;

/** Readers and writers for common protocol field types. Big-endian, like the protocol. */
public final class PacketBuffers {

    private PacketBuffers() {
    }

    /** Reads a VarInt, throwing IllegalArgumentException if longer than 5 bytes. */
    public static int readVarInt(ByteBuffer buf) {
        int value = 0;
        for (int shift = 0; shift < 35; shift += 7) {
            byte b = buf.get();
            value |= (b & 0x7F) << shift;
            if ((b & 0x80) == 0) {
                return value;
            }
        }
        throw new IllegalArgumentException("VarInt longer than 5 bytes");
    }

    /** Writes a VarInt of 1 to 5 bytes at the buffer position. */
    public static void writeVarInt(ByteBuffer buf, int value) {
        while ((value & ~0x7F) != 0) {
            buf.put((byte) ((value & 0x7F) | 0x80));
            value >>>= 7;
        }
        buf.put((byte) value);
    }

    /** Returns the encoded size of a VarInt, 1 to 5 bytes. */
    public static int varIntSize(int value) {
        for (int bytes = 1; bytes < 5; bytes++) {
            if ((value & (-1 << (bytes * 7))) == 0) {
                return bytes;
            }
        }
        return 5;
    }

    /** Reads a VarInt prefixed UTF-8 string with the vanilla per field limit in UTF-16 chars. */
    public static String readString(ByteBuffer buf, int maxLength) {
        int bytes = readVarInt(buf);
        if (bytes < 0 || bytes > maxLength * 3) {
            throw new IllegalArgumentException("String of " + bytes + " bytes exceeds " + maxLength);
        }
        byte[] data = new byte[bytes];
        buf.get(data);
        String s = new String(data, StandardCharsets.UTF_8);
        if (s.length() > maxLength) {
            throw new IllegalArgumentException("String of " + s.length() + " chars exceeds " + maxLength);
        }
        return s;
    }

    /** Writes a VarInt prefixed UTF-8 string. */
    public static void writeString(ByteBuffer buf, String value) {
        byte[] data = value.getBytes(StandardCharsets.UTF_8);
        writeVarInt(buf, data.length);
        buf.put(data);
    }

    /** Reads a UUID as two longs, most significant first. */
    public static UUID readUuid(ByteBuffer buf) {
        return new UUID(buf.getLong(), buf.getLong());
    }

    /** Writes a UUID as two longs, most significant first. */
    public static void writeUuid(ByteBuffer buf, UUID value) {
        buf.putLong(value.getMostSignificantBits());
        buf.putLong(value.getLeastSignificantBits());
    }
}

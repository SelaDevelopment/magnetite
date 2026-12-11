package dev.magnetite.bridge.nbt;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.zip.GZIPInputStream;
import java.util.zip.GZIPOutputStream;

/** The gzip file form of NBT that vanilla NbtIo uses, turned to and from the network form. */
public final class NbtFiles {

    private static final int COMPOUND = 10;

    private NbtFiles() {
    }

    /** Writes a network root compound as a gzip file with an empty root name. */
    public static void writeCompressed(byte[] network, OutputStream out) throws IOException {
        try (DataOutputStream data = new DataOutputStream(new GZIPOutputStream(out))) {
            if (network.length == 0 || network[0] != COMPOUND) {
                throw new IOException("Root tag must be a compound");
            }
            data.writeByte(COMPOUND);
            data.writeShort(0);
            data.write(network, 1, network.length - 1);
        }
    }

    /** Writes a network root compound as gzip file bytes. */
    public static byte[] compress(byte[] network) {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        try {
            writeCompressed(network, bytes);
        } catch (IOException e) {
            throw new IllegalArgumentException(e.getMessage(), e);
        }
        return bytes.toByteArray();
    }

    /** Reads a gzip file with a named root compound, like readCompressed. */
    public static byte[] readCompressed(InputStream in) throws IOException {
        try (DataInputStream data = new DataInputStream(new GZIPInputStream(in))) {
            int id = data.readUnsignedByte();
            if (id != COMPOUND) {
                throw new IOException("Root tag must be a named compound tag");
            }
            data.skipNBytes(data.readUnsignedShort());
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            out.write(COMPOUND);
            data.transferTo(out);
            byte[] network = out.toByteArray();
            // A decode proves the bytes hold one whole compound.
            try {
                Nbt.decodeCompound(network);
            } catch (RuntimeException e) {
                throw new IOException("Malformed NBT", e);
            }
            return network;
        }
    }

    /** Reads gzip file bytes with a named root compound. */
    public static byte[] decompress(byte[] bytes) throws IOException {
        return readCompressed(new ByteArrayInputStream(bytes));
    }
}

package dev.magnetite.bridge;

import java.io.ByteArrayOutputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import org.jspecify.annotations.Nullable;

/** Little endian record buffers shared with Rust. Texts carry an int length in front. */
public final class Wire {

    private Wire() {
    }

    /** Builds a record buffer. */
    public static final class Writer {
        private final ByteArrayOutputStream out = new ByteArrayOutputStream();
        private final ByteBuffer scratch = ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN);

        /** Creates an empty buffer. */
        public Writer() {
        }

        /** Appends an int. */
        public Writer i32(int v) {
            scratch.clear();
            scratch.putInt(v);
            out.write(scratch.array(), 0, 4);
            return this;
        }

        /** Appends a long. */
        public Writer i64(long v) {
            scratch.clear();
            scratch.putLong(v);
            out.write(scratch.array(), 0, 8);
            return this;
        }

        /** Appends a float as its bits. */
        public Writer f32(float v) {
            return i32(Float.floatToIntBits(v));
        }

        /** Appends bytes with their length in front. */
        public Writer bytes(byte[] v) {
            i32(v.length);
            out.write(v, 0, v.length);
            return this;
        }

        /** Appends UTF-8 text with its length in front. */
        public Writer text(String v) {
            return bytes(v.getBytes(StandardCharsets.UTF_8));
        }

        /** Appends raw bytes without a length. */
        public Writer raw(byte[] v) {
            out.write(v, 0, v.length);
            return this;
        }

        /** Returns the bytes written so far. */
        public byte[] toBytes() {
            return out.toByteArray();
        }

        /** Tells whether nothing was written. */
        public boolean isEmpty() {
            return out.size() == 0;
        }
    }

    /** Reads a record buffer. Reads past the end throw. */
    public static final class Reader {
        private final ByteBuffer in;

        /** Wraps a buffer. */
        public Reader(byte[] bytes) {
            this.in = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN);
        }

        /** Tells whether bytes are left. */
        public boolean hasMore() {
            return in.hasRemaining();
        }

        /** Reads an int. */
        public int i32() {
            return in.getInt();
        }

        /** Reads a long. */
        public long i64() {
            return in.getLong();
        }

        /** Reads bytes with their length in front. */
        public byte[] bytes() {
            int n = in.getInt();
            if (n < 0 || n > in.remaining()) {
                throw new IllegalArgumentException("Bad length " + n);
            }
            byte[] out = new byte[n];
            in.get(out);
            return out;
        }

        /** Reads UTF-8 text with its length in front. */
        public String text() {
            return new String(bytes(), StandardCharsets.UTF_8);
        }
    }

    /** Splits account list records of seven texts each. */
    public static List<String[]> records(byte @Nullable [] bytes) {
        List<String[]> out = new ArrayList<>();
        if (bytes == null) {
            return out;
        }
        Reader reader = new Reader(bytes);
        while (reader.hasMore()) {
            String[] record = new String[7];
            for (int i = 0; i < record.length; i++) {
                record[i] = reader.text();
            }
            out.add(record);
        }
        return out;
    }
}

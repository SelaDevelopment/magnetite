package dev.magnetite.bridge.plugin;

import java.io.ByteArrayOutputStream;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/** The table of names and references at the start of a class file. */
final class ClassNames {

    static final int UTF8 = 1;
    static final int CLASS = 7;
    static final int FIELD = 9;
    static final int METHOD = 10;
    static final int INTERFACE_METHOD = 11;
    static final int NAME_AND_TYPE = 12;
    static final int HANDLE = 15;

    private static final int FIRST = 10;
    private static final int MOST = 0xffff;

    private final byte[] bytes;
    private final ByteBuffer in;
    private final int[] at;
    private final int end;
    private final Map<Integer, byte[]> changed = new HashMap<>();
    private final List<byte[]> added = new ArrayList<>();

    ClassNames(byte[] bytes) {
        this.bytes = bytes;
        this.in = ByteBuffer.wrap(bytes);
        this.at = new int[number(8)];
        int next = FIRST;
        for (int i = 1; i < at.length; i++) {
            at[i] = next;
            int kind = bytes[next];
            next += size(kind, next);
            // Long and double values take two places.
            if (kind == 5 || kind == 6) {
                i++;
            }
        }
        this.end = next;
    }

    private int size(int kind, int from) {
        return switch (kind) {
            case UTF8 -> 3 + number(from + 1);
            case 3, 4, FIELD, METHOD, INTERFACE_METHOD, NAME_AND_TYPE, 17, 18 -> 5;
            case 5, 6 -> 9;
            case HANDLE -> 4;
            case CLASS, 8, 16, 19, 20 -> 3;
            default -> throw new IllegalArgumentException("Unknown constant " + kind);
        };
    }

    private int number(int from) {
        return in.getShort(from) & MOST;
    }

    /** Returns how many places the class file had. */
    int size() {
        return at.length;
    }

    /** Returns the kind of a place or 0 for an empty one. */
    int kind(int place) {
        return at[place] == 0 ? 0 : bytes[at[place]];
    }

    /** Returns a number of a place. */
    int part(int place, int index) {
        return number(at[place] + 1 + 2 * index);
    }

    /** Returns the kind of call a method handle makes. */
    int call(int handle) {
        return bytes[at[handle] + 1];
    }

    /** Returns the member a method handle calls. */
    int member(int handle) {
        return number(at[handle] + 2);
    }

    /** Returns a text without translating rare letters. */
    String text(int place) {
        return new String(bytes, at[place] + 3, number(at[place] + 1), StandardCharsets.ISO_8859_1);
    }

    /** Returns the class of a member. */
    String owner(int member) {
        return text(part(part(member, 0), 0));
    }

    /** Returns the name of a member. */
    String name(int member) {
        return text(part(part(member, 1), 0));
    }

    /** Returns the descriptor of a member. */
    String type(int member) {
        return text(part(part(member, 1), 1));
    }

    /** Changes a text. */
    void setText(int place, String text) {
        changed.put(place, utf8(text));
    }

    /** Points a member somewhere else. */
    void setMember(int place, int kind, String owner, String name, String type) {
        changed.put(place, member(kind, owner, name, type));
    }

    /** Points a method handle to another member. */
    void setHandle(int place, int call, int kind, String owner, String name, String type) {
        int target = add(member(kind, owner, name, type));
        changed.put(place, new byte[] {HANDLE, (byte) call, (byte) (target >> 8), (byte) target});
    }

    private byte[] member(int kind, String owner, String name, String type) {
        int type1 = add(pair(CLASS, add(utf8(owner))));
        int type2 = add(pair(NAME_AND_TYPE, add(utf8(name)), add(utf8(type))));
        return pair(kind, type1, type2);
    }

    private int add(byte[] entry) {
        added.add(entry);
        return at.length + added.size() - 1;
    }

    private static byte[] pair(int kind, int... places) {
        ByteBuffer out = ByteBuffer.allocate(1 + 2 * places.length).put((byte) kind);
        for (int place : places) {
            out.putShort((short) place);
        }
        return out.array();
    }

    private static byte[] utf8(String text) {
        byte[] letters = text.getBytes(StandardCharsets.ISO_8859_1);
        return ByteBuffer.allocate(3 + letters.length).put((byte) UTF8).putShort((short) letters.length).put(letters)
                .array();
    }

    /** Returns the class file with the changes. */
    byte[] write() {
        int count = at.length + added.size();
        if (changed.isEmpty() || count > MOST) {
            return bytes;
        }
        ByteArrayOutputStream out = new ByteArrayOutputStream(bytes.length + 64 * added.size());
        out.write(bytes, 0, 8);
        out.write(count >> 8);
        out.write(count);
        for (int i = 1; i < at.length; i++) {
            byte[] now = changed.get(i);
            if (now != null) {
                out.writeBytes(now);
            } else if (at[i] != 0) {
                out.write(bytes, at[i], size(bytes[at[i]], at[i]));
            }
        }
        added.forEach(out::writeBytes);
        out.write(bytes, end, bytes.length - end);
        return out.toByteArray();
    }
}

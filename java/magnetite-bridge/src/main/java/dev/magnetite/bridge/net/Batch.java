package dev.magnetite.bridge.net;

import java.util.Arrays;

/** Packets for one client in the order they go out. */
public final class Batch {

    private Object[] packets;
    private boolean[] wide;
    private int count;

    public Batch(int size) {
        packets = new Object[size];
        wide = new boolean[size];
    }

    /** Adds a packet. A wide one goes to everyone near and needs no Server thread. */
    public void add(Object packet, boolean isWide) {
        if (count == packets.length) {
            packets = Arrays.copyOf(packets, count * 2 + 1);
            wide = Arrays.copyOf(wide, packets.length);
        }
        packets[count] = packet;
        wide[count++] = isWide;
    }

    /** Returns the number of packets. */
    public int count() {
        return count;
    }

    /** Returns a packet. */
    public Object packet(int index) {
        return packets[index];
    }

    /** Tells whether a packet goes to everyone near. */
    public boolean isWide(int index) {
        return wide[index];
    }
}

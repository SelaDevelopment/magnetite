package dev.magnetite.bridge.net;

import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;

/** The Minecraft packet classes plugin classes name, collected as each plugin class loads. */
public final class PacketInterest {

    private static final String PROTOCOL = "net/minecraft/network/protocol/";
    private static final String PACKET = PROTOCOL + "Packet";
    // Classes that list every packet of a protocol. A plugin naming one may handle any packet.
    private static final Set<String> MACHINERY = Set.of(
            "net/minecraft/network/codec/IdDispatchCodec", PROTOCOL + "game/GameProtocols",
            PROTOCOL + "configuration/ConfigurationProtocols", PROTOCOL + "login/LoginProtocols");

    private static final Set<String> NAMES = ConcurrentHashMap.newKeySet();
    private static final AtomicInteger VERSION = new AtomicInteger();
    private static volatile boolean all;

    private PacketInterest() {
    }

    /** Notes the text of one constant pool entry of a plugin class. */
    public static void note(String text) {
        if (all) {
            return;
        }
        if (text.contains("net.minecraft.network.protocol")) {
            wantAll();
            return;
        }
        int from = text.indexOf(PROTOCOL);
        while (from >= 0) {
            int end = from;
            while (end < text.length() && ";<>[()".indexOf(text.charAt(end)) < 0) {
                end++;
            }
            add(text.substring(from, end));
            from = text.indexOf(PROTOCOL, end);
        }
        for (String m : MACHINERY) {
            if (text.equals(m) || text.contains("L" + m + ";")) {
                wantAll();
                return;
            }
        }
    }

    private static void add(String name) {
        if (!name.equals(PACKET) && NAMES.add(name)) {
            VERSION.incrementAndGet();
        }
    }

    /** Makes every packet wanted. */
    public static void wantAll() {
        if (!all) {
            all = true;
            VERSION.incrementAndGet();
        }
    }

    /** Tells whether every packet is wanted. */
    public static boolean all() {
        return all;
    }

    /** Returns the wanted class names, internal form. */
    public static Set<String> names() {
        return NAMES;
    }

    /** Returns a number that changes whenever the wanted set grows. */
    public static int version() {
        return VERSION.get();
    }
}

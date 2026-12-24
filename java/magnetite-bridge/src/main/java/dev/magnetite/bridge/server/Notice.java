package dev.magnetite.bridge.server;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import net.kyori.adventure.text.Component;
import org.jspecify.annotations.Nullable;

/** A join or quit message with what Rust plugins made of it before. */
record Notice(@Nullable Component message, boolean back) {

    private static final int GET = 0;
    private static final int TELL = 1;

    private static final int HIDDEN = 1;
    private static final int TEXT = 2;

    /** Returns the message the event of a player begins with. */
    static Notice of(int player, Component usual) {
        if (!HostCall.available()) {
            return new Notice(usual, false);
        }
        HostCall.Result r = HostCall.call(HostCall.NOTICE, 0, new Wire.Writer().i32(GET).i32(player).toBytes());
        return r.ok() ? read(r.reader(), usual) : new Notice(usual, false);
    }

    /** Reads the answer of the host call. */
    static Notice read(Wire.Reader in, Component usual) {
        Component message = switch (in.i32()) {
            case HIDDEN -> null;
            case TEXT -> Text.fromJson(in.text());
            default -> usual;
        };
        return new Notice(message, in.i32() != 0);
    }

    /** Broadcasts what the listeners left and tells Rust plugins. */
    void finish(MagnetiteServer server, int player, @Nullable Component result) {
        boolean shown = result != null && !result.equals(Component.empty());
        if (back) {
            Wire.Writer w = new Wire.Writer().i32(TELL).i32(player).i32(shown ? TEXT : HIDDEN);
            HostCall.call(HostCall.NOTICE, 0, (shown ? w.text(Text.toJson(result)) : w).toBytes());
        }
        if (shown) {
            server.broadcastToAll(result);
        }
    }
}

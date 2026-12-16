package dev.magnetite.bridge.server;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import org.jspecify.annotations.Nullable;

/** The rules of loot containers that fill again. */
public record LootRules(boolean refill, boolean once, long again) {

    private static final int RULES = 24;
    private static final LootRules USUAL = new LootRules(false, true, -1);

    /** The rules the server runs with. */
    public static LootRules current() {
        HostCall.Result r = HostCall.ask(HostCall.SERVER, 0, new Wire.Writer().i32(RULES).toBytes());
        if (!r.ok()) {
            return USUAL;
        }
        Wire.Reader in = r.reader();
        return new LootRules(in.i32() != 0, in.i32() != 0, in.i64());
    }

    /** True when a player who looted a container at a time may loot it now. */
    public boolean allows(@Nullable Long looted) {
        return looted == null || !once || again >= 0 && looted + again < System.currentTimeMillis();
    }
}

package dev.magnetite.bridge.server;

import com.destroystokyo.paper.event.profile.FillProfileEvent;
import com.destroystokyo.paper.event.profile.LookupProfileEvent;
import com.destroystokyo.paper.event.profile.PreFillProfileEvent;
import com.destroystokyo.paper.event.profile.PreLookupProfileEvent;
import com.destroystokyo.paper.profile.PlayerProfile;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetitePlayerProfile;
import dev.magnetite.bridge.entity.PlayerProfiles;
import java.util.Set;
import java.util.UUID;

/** Hook events of account lookups. */
final class ProfileHooks {

    static final int BEFORE_LOOKUP = 338;
    static final int LOOKED_UP = 339;
    static final int BEFORE_FILL = 340;
    static final int FILLED = 341;

    // Lookups run on network threads.
    static final Set<Integer> NETWORK = Set.of(BEFORE_LOOKUP, LOOKED_UP, BEFORE_FILL, FILLED);

    private ProfileHooks() {
    }

    static void add() {
        Hooks.on(BEFORE_LOOKUP, "BEFORE_LOOKUP", ProfileHooks::beforeLookup, PreLookupProfileEvent::getHandlerList);
        Hooks.on(LOOKED_UP, "LOOKED_UP", in -> {
            Hooks.call(in, new LookupProfileEvent(profile(in)));
            return Hooks.NONE;
        }, LookupProfileEvent::getHandlerList);
        Hooks.on(BEFORE_FILL, "BEFORE_FILL", ProfileHooks::beforeFill, PreFillProfileEvent::getHandlerList);
        Hooks.on(FILLED, "FILLED", ProfileHooks::filled, FillProfileEvent::getHandlerList);
    }

    private static PlayerProfile profile(EventIn in) {
        UUID id = new UUID(in.i64(), in.i64());
        String name = in.text();
        return MagnetitePlayerProfile.of(id, name.isEmpty() ? null : name);
    }

    // Name. Result the account a plugin knows.
    private static byte[] beforeLookup(EventIn in) {
        UUID id = Hooks.call(in, new PreLookupProfileEvent(in.text())).getUUID();
        Wire.Writer w = new Wire.Writer().i32(id == null ? 0 : 1);
        return id == null ? w.toBytes()
                : w.i64(id.getMostSignificantBits()).i64(id.getLeastSignificantBits()).toBytes();
    }

    // Account. Result the name and the properties a plugin knows.
    private static byte[] beforeFill(EventIn in) {
        PlayerProfile profile = Hooks.call(in, new PreFillProfileEvent(profile(in))).getPlayerProfile();
        String name = profile.getName();
        return PlayerProfiles.writeProperties(new Wire.Writer().text(name == null ? "" : name),
                profile.getProperties()).toBytes();
    }

    // Account and its properties. Result the properties to keep.
    private static byte[] filled(EventIn in) {
        PlayerProfile profile = profile(in);
        profile.setProperties(PlayerProfiles.readProperties(in.in));
        Hooks.call(in, new FillProfileEvent(profile));
        return PlayerProfiles.writeProperties(new Wire.Writer(), profile.getProperties()).toBytes();
    }
}

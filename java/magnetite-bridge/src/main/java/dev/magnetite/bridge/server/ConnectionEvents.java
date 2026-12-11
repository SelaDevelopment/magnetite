package dev.magnetite.bridge.server;

import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import java.util.UUID;
import net.kyori.adventure.key.InvalidKeyException;
import net.kyori.adventure.key.Key;
import org.bukkit.event.player.PlayerResourcePackStatusEvent;

/** Builds the play connection events, resource pack answers and custom clicks. */
final class ConnectionEvents {

    private static final byte[] NONE = new byte[0];

    private ConnectionEvents() {
    }

    // Player, pack id and vanilla action. Like Paper the Adventure callback runs before the event.
    static byte[] packStatus(MagnetiteServer server, Wire.Reader in) {
        int id = in.i32();
        UUID pack = new UUID(in.i64(), in.i64());
        int action = in.i32();
        MagnetitePlayer player = server.players().getOrCreate(id);
        if (player == null) {
            return NONE;
        }
        PlayerResourcePackStatusEvent.Status status = player.packAnswer(pack, action);
        if (status != null) {
            server.plugins().callEvent(new PlayerResourcePackStatusEvent(player, pack, status));
        }
        return NONE;
    }

    // Player, action id, then a flag and the payload as SNBT and network NBT when set.
    static byte[] customClick(MagnetiteServer server, Wire.Reader in) {
        int id = in.i32();
        String name = in.text();
        String snbt = null;
        byte[] nbt = null;
        if (in.i32() != 0) {
            snbt = in.text();
            nbt = in.bytes();
        }
        MagnetitePlayer player = server.players().getOrCreate(id);
        if (player == null) {
            return NONE;
        }
        Key key;
        try {
            key = Key.key(name);
        } catch (InvalidKeyException e) {
            return NONE;
        }
        server.plugins().callEvent(new MagnetiteCustomClickEvent(key, player.getConnection(), snbt, nbt));
        return NONE;
    }
}

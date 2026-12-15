package dev.magnetite.bridge.server;

import com.destroystokyo.paper.event.player.PlayerUseUnknownEntityEvent;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.ConfiguringConnection;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import io.papermc.paper.dialog.DialogResponseView;
import io.papermc.paper.event.connection.configuration.AsyncPlayerConnectionConfigureEvent;
import io.papermc.paper.event.player.PlayerClientLoadedWorldEvent;
import java.util.UUID;
import net.kyori.adventure.key.InvalidKeyException;
import net.kyori.adventure.key.Key;
import org.bukkit.event.player.PlayerResourcePackStatusEvent;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** Builds the events of what a client sends about itself, its packs, custom clicks and packet entities. */
final class ConnectionEvents {

    private static final byte[] NONE = new byte[0];

    private ConnectionEvents() {
    }

    // Player, pack id and vanilla action. The Adventure callback runs before the event.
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

    // Player, entity id, hand, then a flag and the hit position, which attacks do not have.
    static byte[] useUnknown(MagnetiteServer server, Wire.Reader in) {
        MagnetitePlayer player = server.players().getOrCreate(in.i32());
        int entity = in.i32();
        EquipmentSlot hand = in.i32() == 0 ? EquipmentSlot.HAND : EquipmentSlot.OFF_HAND;
        boolean attack = in.i32() == 0;
        @Nullable Vector at = attack ? null : new Vector(Double.longBitsToDouble(in.i64()),
                Double.longBitsToDouble(in.i64()), Double.longBitsToDouble(in.i64()));
        if (player != null) {
            server.plugins().callEvent(new PlayerUseUnknownEntityEvent(player, entity, attack, hand, at));
        }
        return NONE;
    }

    // Player and whether the wait for its client ran out.
    static byte[] loaded(MagnetiteServer server, Wire.Reader in) {
        MagnetitePlayer player = server.players().getOrCreate(in.i32());
        boolean timeout = in.i32() != 0;
        if (player != null) {
            server.plugins().callEvent(new PlayerClientLoadedWorldEvent(player, timeout));
        }
        return NONE;
    }

    // The connection waits until every listener returns.
    static byte[] configure(MagnetiteServer server, Wire.Reader in) {
        server.plugins().callEvent(new AsyncPlayerConnectionConfigureEvent(ConfiguringConnection.open(in)));
        return NONE;
    }

    static byte[] configureAnswer(Wire.Reader in) {
        ConfiguringConnection.answer(in);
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
        var event = new MagnetiteCustomClickEvent(key, player.getConnection(), snbt, nbt);
        DialogResponseView answer = event.getDialogResponseView();
        if (answer != null && key.equals(ClickCallbacks.DIALOG_CLICK)) {
            ClickCallbacks.runDialog(player, answer);
        }
        server.plugins().callEvent(event);
        return NONE;
    }
}

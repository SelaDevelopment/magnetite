package dev.magnetite.bridge.server;

import dev.magnetite.bridge.nbt.Nbt;
import io.papermc.paper.connection.PlayerCommonConnection;
import io.papermc.paper.dialog.DialogResponseView;
import io.papermc.paper.event.player.PlayerCustomClickEvent;
import java.util.Map;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.nbt.api.BinaryTagHolder;
import org.jspecify.annotations.Nullable;

/** Paper custom click event, with the tag as SNBT and the dialog response as network NBT. */
final class MagnetiteCustomClickEvent extends PlayerCustomClickEvent {

    private final @Nullable BinaryTagHolder tag;
    private final @Nullable DialogResponseView view;

    MagnetiteCustomClickEvent(Key identifier, PlayerCommonConnection connection, @Nullable String snbt,
            byte @Nullable [] nbt) {
        super(identifier, connection);
        this.tag = snbt == null ? null : BinaryTagHolder.binaryTagHolder(snbt);
        // Like Paper only a compound payload, which dialogs send, has a response view.
        this.view = tag != null && nbt != null && Nbt.decode(nbt) instanceof Map<?, ?> map
                ? new ResponseView(tag, map) : null;
    }

    @Override
    public @Nullable BinaryTagHolder getTag() {
        return tag;
    }

    @Override
    public @Nullable DialogResponseView getDialogResponseView() {
        return view;
    }

    // Reads values like the vanilla CompoundTag getters, numbers give booleans and floats.
    private record ResponseView(BinaryTagHolder payload, Map<?, ?> values) implements DialogResponseView {

        @Override
        public @Nullable String getText(String key) {
            return values.get(key) instanceof String s ? s : null;
        }

        @Override
        public @Nullable Boolean getBoolean(String key) {
            Object value = values.get(key);
            if (value instanceof Boolean b) {
                return b;
            }
            return value instanceof Number n ? n.byteValue() != 0 : null;
        }

        @Override
        public @Nullable Float getFloat(String key) {
            return values.get(key) instanceof Number n ? n.floatValue() : null;
        }
    }
}

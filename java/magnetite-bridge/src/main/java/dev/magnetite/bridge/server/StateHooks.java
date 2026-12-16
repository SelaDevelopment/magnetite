package dev.magnetite.bridge.server;

import dev.magnetite.bridge.entity.MagnetitePlayer;
import net.kyori.adventure.text.Component;
import org.bukkit.GameMode;
import org.bukkit.event.player.PlayerGameModeChangeEvent;

/** Events about changes of what a player is and may do. */
final class StateHooks {

    static final int GAME_MODE = 342;

    private StateHooks() {
    }

    static void add() {
        Hooks.on(GAME_MODE, "GAME_MODE", StateHooks::gameMode, PlayerGameModeChangeEvent::getHandlerList);
    }

    private static byte[] gameMode(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        @SuppressWarnings("deprecation")
        GameMode mode = GameMode.getByValue(in.i32());
        String cause = in.text();
        if (player == null || mode == null) {
            return Hooks.NONE;
        }
        PlayerGameModeChangeEvent event = Hooks.call(in, new PlayerGameModeChangeEvent(player, mode,
                EventIn.named(PlayerGameModeChangeEvent.Cause.class, cause, PlayerGameModeChangeEvent.Cause.UNKNOWN),
                null));
        Component message = event.cancelMessage();
        return EventIn.result(event.isCancelled()).text(message == null ? "" : Text.toJson(message)).toBytes();
    }
}

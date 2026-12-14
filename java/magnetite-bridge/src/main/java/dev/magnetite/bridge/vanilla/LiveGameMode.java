package dev.magnetite.bridge.vanilla;

import net.minecraft.server.level.ServerPlayerGameMode;
import net.minecraft.world.level.GameType;
import org.bukkit.GameMode;

/** The game mode state of an online player, which Rust keeps. */
final class LiveGameMode extends ServerPlayerGameMode {

    // Never runs, the bridge allocates the state without a constructor.
    private LiveGameMode() {
        super(null);
        throw new IllegalStateException();
    }

    /** Makes the state of a player. */
    static LiveGameMode of(LivePlayer player) {
        LiveGameMode made = Players.allocate(LiveGameMode.class);
        WorldLevel.set(ServerPlayerGameMode.class, "player", made, player);
        return made;
    }

    @Override
    public GameType getGameModeForPlayer() {
        return player.gameMode();
    }

    @Override
    public GameType getPreviousGameModeForPlayer() {
        GameMode last = player.getBukkitEntity().getPreviousGameMode();
        return last == null ? null : GameType.byId(last.getValue());
    }

    @Override
    public boolean isSurvival() {
        return player.gameMode().isSurvival();
    }

    @Override
    public boolean isCreative() {
        return player.isCreative();
    }

    @Override
    @SuppressWarnings("deprecation")
    public boolean changeGameModeForPlayer(GameType type) {
        if (type == player.gameMode()) {
            return false;
        }
        player.getBukkitEntity().setGameMode(GameMode.getByValue(type.getId()));
        return true;
    }
}

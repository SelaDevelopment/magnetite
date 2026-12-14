package dev.magnetite.bridge.server;

import dev.magnetite.bridge.Wire;
import io.papermc.paper.block.bed.BedEnterAction;
import io.papermc.paper.block.bed.BedEnterProblem;
import io.papermc.paper.block.bed.BedRuleResult;
import io.papermc.paper.event.player.PlayerBedFailEnterEvent.FailReason;
import net.kyori.adventure.text.Component;
import org.bukkit.event.player.PlayerBedEnterEvent.BedEnterResult;
import org.jspecify.annotations.Nullable;

/** A try to sleep in a bed, with the result as Rust numbers it. */
record BedTry(BedEnterResult result, BedRuleResult canSetSpawn, @Nullable Component errorMessage)
        implements BedEnterAction {

    /** Reads the problem, the respawn point result and the message. */
    static BedTry read(Wire.Reader in) {
        BedEnterResult result = switch (in.i32()) {
            case 0 -> BedEnterResult.OK;
            case 1 -> BedEnterResult.NOT_POSSIBLE_HERE;
            case 2 -> BedEnterResult.NOT_POSSIBLE_NOW;
            case 3 -> BedEnterResult.TOO_FAR_AWAY;
            case 4 -> BedEnterResult.OBSTRUCTED;
            case 5 -> BedEnterResult.NOT_SAFE;
            case 7 -> BedEnterResult.EXPLOSION;
            default -> BedEnterResult.OTHER_PROBLEM;
        };
        BedRuleResult spawn = switch (in.i32()) {
            case 0 -> BedRuleResult.ALLOWED;
            case 1 -> BedRuleResult.TOO_MUCH_LIGHT;
            default -> BedRuleResult.NEVER;
        };
        String message = in.text();
        return new BedTry(result, spawn, message.isEmpty() ? null : Text.fromJson(message));
    }

    /** The reason of the failed event. */
    FailReason failReason() {
        return result == BedEnterResult.OK ? FailReason.OTHER_PROBLEM : FailReason.valueOf(result.name());
    }

    @Override
    public BedRuleResult canSleep() {
        return switch (result) {
            case NOT_POSSIBLE_NOW -> BedRuleResult.TOO_MUCH_LIGHT;
            case NOT_POSSIBLE_HERE, EXPLOSION -> BedRuleResult.NEVER;
            default -> BedRuleResult.ALLOWED;
        };
    }

    @Override
    public @Nullable BedEnterProblem problem() {
        return switch (result) {
            case TOO_FAR_AWAY -> BedEnterProblem.TOO_FAR_AWAY;
            case OBSTRUCTED -> BedEnterProblem.OBSTRUCTED;
            case NOT_SAFE -> BedEnterProblem.NOT_SAFE;
            case EXPLOSION -> BedEnterProblem.EXPLOSION;
            case OTHER_PROBLEM -> BedEnterProblem.OTHER;
            default -> null;
        };
    }
}

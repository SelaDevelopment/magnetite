package io.papermc.paper.block.bed;

import net.kyori.adventure.text.Component;
import org.jspecify.annotations.Nullable;

/** Paper bed problem service. */
public final class MagnetiteBedProblems implements BedEnterActionBridge {

    record Problem(@Nullable Component errorMessage) implements BedEnterProblem {
        static Problem of(String key) {
            return new Problem(Component.translatable(key));
        }
    }

    /** Creates the service. Called by the service loader. */
    public MagnetiteBedProblems() {
    }

    @Override
    public BedEnterProblem createTooFarAwayProblem() {
        return Problem.of("block.minecraft.bed.too_far_away");
    }

    @Override
    public BedEnterProblem createObstructedProblem() {
        return Problem.of("block.minecraft.bed.obstructed");
    }

    @Override
    public BedEnterProblem createNotSafeProblem() {
        return Problem.of("block.minecraft.bed.not_safe");
    }

    @Override
    public BedEnterProblem createExplosionProblem() {
        return new Problem(null);
    }

    @Override
    public BedEnterProblem createOtherProblem() {
        return new Problem(null);
    }
}

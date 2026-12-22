package dev.magnetite.bridge.vanilla;

import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.PalettedContainer;

/** What Minecraft sections ask when their blocks live in Rust. */
public final class SectionReads {

    private SectionReads() {
    }

    /** Returns the blocks of a section with current data. */
    public static <T> PalettedContainer<T> fresh(PalettedContainer<T> blocks) {
        if (blocks instanceof LiveContainer<T> live) {
            live.refresh();
        }
        return blocks;
    }

    /** Tells whether the blocks live in Rust. */
    public static boolean live(PalettedContainer<BlockState> blocks) {
        return blocks instanceof LiveContainer;
    }

    /** Tells whether any block is not air. */
    public static boolean filled(PalettedContainer<BlockState> blocks) {
        return blocks.maybeHas(state -> !state.isAir());
    }

    /** Tells whether any block is not air. */
    public static boolean empty(PalettedContainer<BlockState> blocks) {
        return !filled(blocks);
    }

    /** Tells whether any block holds a fluid. */
    public static boolean wet(PalettedContainer<BlockState> blocks) {
        return blocks.maybeHas(state -> !state.getFluidState().isEmpty());
    }

    /** Tells whether any block takes random ticks. */
    public static boolean ticks(PalettedContainer<BlockState> blocks) {
        return blocks.maybeHas(BlockState::isRandomlyTicking);
    }

    /** Tells whether any fluid takes random ticks. */
    public static boolean fluidTicks(PalettedContainer<BlockState> blocks) {
        return blocks.maybeHas(state -> state.getFluidState().isRandomlyTicking());
    }
}

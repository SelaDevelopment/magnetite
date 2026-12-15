package dev.magnetite.bridge.entity;

import org.bukkit.Input;

/** The movement keys a player holds. */
public record KeyInput(int keys) implements Input {
    @Override
    public boolean isForward() {
        return (keys & 1) != 0;
    }

    @Override
    public boolean isBackward() {
        return (keys & 2) != 0;
    }

    @Override
    public boolean isLeft() {
        return (keys & 4) != 0;
    }

    @Override
    public boolean isRight() {
        return (keys & 8) != 0;
    }

    @Override
    public boolean isJump() {
        return (keys & 16) != 0;
    }

    @Override
    public boolean isSneak() {
        return (keys & 32) != 0;
    }

    @Override
    public boolean isSprint() {
        return (keys & 64) != 0;
    }
}

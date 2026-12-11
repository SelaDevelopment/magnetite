package io.papermc.paper.datacomponent.item.attribute;

import java.util.Objects;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.ComponentLike;

/** Paper attribute modifier display service. */
public final class MagnetiteAttributeDisplays implements AttributeModifierDisplayBridge {

    /** Creates the service. Called by the service loader. */
    public MagnetiteAttributeDisplays() {
    }

    record Reset() implements AttributeModifierDisplay.Default {
    }

    record Hide() implements AttributeModifierDisplay.Hidden {
    }

    record Text(Component text) implements AttributeModifierDisplay.OverrideText {
    }

    private static final Reset RESET = new Reset();
    private static final Hide HIDDEN = new Hide();

    @Override
    public AttributeModifierDisplay.Default reset() {
        return RESET;
    }

    @Override
    public AttributeModifierDisplay.Hidden hidden() {
        return HIDDEN;
    }

    @Override
    public AttributeModifierDisplay.OverrideText override(ComponentLike text) {
        return new Text(Objects.requireNonNull(text, "text").asComponent());
    }
}

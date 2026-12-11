package dev.magnetite.bridge.command;

import com.mojang.brigadier.Message;
import io.papermc.paper.command.brigadier.MessageComponentSerializer;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer;

/** Converts between Brigadier messages and Adventure components. Paper API service. */
public final class ComponentMessages implements MessageComponentSerializer {

    /** A Brigadier message that carries a component. */
    public record ComponentMessage(Component component) implements Message {
        @Override
        public String getString() {
            return PlainTextComponentSerializer.plainText().serialize(component);
        }
    }

    /** Creates the service. Called by the service loader. */
    public ComponentMessages() {
    }

    /** Turns any message into a component. */
    public static Component component(Message message) {
        return message instanceof ComponentMessage holder ? holder.component() : Component.text(message.getString());
    }

    @Override
    public Component deserialize(Message input) {
        return component(input);
    }

    @Override
    public Message serialize(Component component) {
        return new ComponentMessage(component);
    }
}

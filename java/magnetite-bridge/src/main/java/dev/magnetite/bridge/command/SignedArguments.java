package dev.magnetite.bridge.command;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.server.Text;
import io.papermc.paper.command.brigadier.CommandSourceStack;
import java.time.Instant;
import net.kyori.adventure.chat.ChatType;
import net.kyori.adventure.chat.SignedMessage;
import net.kyori.adventure.identity.Identity;
import net.kyori.adventure.text.Component;
import org.jspecify.annotations.Nullable;

/** Signed message arguments of player commands. */
public final class SignedArguments {

    private static final int RESOLVE = 0;
    private static final int SEND = 1;

    private SignedArguments() {
    }

    /** A message from a player command argument, held by Rust under a ticket. */
    record PlayerSigned(Identity identity, Instant timestamp, long salt, SignedMessage.@Nullable Signature signature,
            String message, long ticket) implements SignedMessage {

        @Override
        public @Nullable Component unsignedContent() {
            return null;
        }
    }

    /** Resolves a message argument of the command that runs now. */
    public static SignedMessage resolve(String argument, String content, CommandSourceStack source) {
        if (!(source.getSender() instanceof MagnetitePlayer player) || !HostCall.available()) {
            return SignedMessage.system(content, Component.text(content));
        }
        HostCall.Result r = HostCall.call(HostCall.SIGNED, 0,
                new Wire.Writer().i32(RESOLVE).i32(player.id()).text(argument).text(content).toBytes());
        if (!r.ok()) {
            return SignedMessage.system(content, Component.text(content));
        }
        Wire.Reader in = r.reader();
        long ticket = in.i64();
        boolean signed = in.i32() != 0;
        long timestamp = in.i64();
        long salt = in.i64();
        byte[] bytes = in.bytes();
        SignedMessage.Signature signature = signed && bytes.length > 0 ? SignedMessage.signature(bytes) : null;
        return new PlayerSigned(Identity.identity(player.getUniqueId()), Instant.ofEpochMilli(timestamp), salt,
                signature, content, ticket);
    }

    /** Sends a resolved message to one player as player chat. */
    public static boolean send(SignedMessage message, ChatType.Bound bound, int recipient) {
        if (!(message instanceof PlayerSigned held)) {
            return false;
        }
        Component target = bound.target();
        Wire.Writer w = new Wire.Writer().i32(SEND).i64(held.ticket()).i32(recipient)
                .text(bound.type().key().asString()).text(Text.toJson(bound.name()))
                .text(target == null ? "" : Text.toJson(target)).text("");
        return HostCall.call(HostCall.SIGNED, 0, w.toBytes()).ok();
    }
}

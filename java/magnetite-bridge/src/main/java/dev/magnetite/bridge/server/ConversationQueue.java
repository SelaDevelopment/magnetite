package dev.magnetite.bridge.server;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Deque;
import java.util.List;
import java.util.logging.Level;
import org.bukkit.conversations.Conversation;
import org.bukkit.conversations.ConversationAbandonedEvent;
import org.bukkit.conversations.ManuallyAbandonedConversationCanceller;
import org.jspecify.annotations.Nullable;

/** The conversations of one sender where only the first one talks. */
@SuppressWarnings({"deprecation", "removal"})
public final class ConversationQueue {

    private final Deque<Conversation> waiting = new ArrayDeque<>();

    private synchronized @Nullable Conversation current() {
        return waiting.peekFirst();
    }

    /** Returns whether a conversation runs. */
    public boolean isConversing() {
        return current() != null;
    }

    /** Returns whether the running conversation hides other chat. */
    public boolean isModal() {
        Conversation current = current();
        return current != null && current.isModal();
    }

    /** Hands a line to the running conversation. */
    public void accept(String input) {
        Conversation current = current();
        if (current == null) {
            return;
        }
        try {
            current.acceptInput(input);
        } catch (Throwable t) {
            warn(current, "Unexpected exception while handling conversation input", t);
        }
    }

    /** Adds a conversation and starts it when no other one runs. */
    public boolean begin(Conversation conversation) {
        synchronized (this) {
            if (waiting.contains(conversation)) {
                return true;
            }
            waiting.addLast(conversation);
            if (waiting.peekFirst() != conversation) {
                return true;
            }
        }
        conversation.begin();
        conversation.outputNextPrompt();
        return true;
    }

    /** Ends a conversation as its plugin asked. */
    public void abandon(Conversation conversation) {
        abandon(conversation, byHand(conversation));
    }

    /** Ends a conversation and lets the next one talk. */
    public void abandon(Conversation conversation, ConversationAbandonedEvent details) {
        boolean first;
        Conversation next;
        synchronized (this) {
            if (waiting.isEmpty()) {
                return;
            }
            first = waiting.peekFirst() == conversation;
            waiting.remove(conversation);
            next = waiting.peekFirst();
        }
        if (first) {
            conversation.abandon(details);
        }
        if (next != null) {
            next.outputNextPrompt();
        }
    }

    /** Ends every conversation. */
    public void abandonAll() {
        List<Conversation> all;
        synchronized (this) {
            all = new ArrayList<>(waiting);
            waiting.clear();
        }
        for (Conversation conversation : all) {
            try {
                conversation.abandon(byHand(conversation));
            } catch (Throwable t) {
                warn(conversation, "Abandoning a conversation failed", t);
            }
        }
    }

    private static ConversationAbandonedEvent byHand(Conversation conversation) {
        return new ConversationAbandonedEvent(conversation, new ManuallyAbandonedConversationCanceller());
    }

    private static void warn(Conversation conversation, String what, Throwable t) {
        conversation.getContext().getPlugin().getLogger().log(Level.WARNING, what, t);
    }
}

package dev.magnetite.bridge.command;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.HashMap;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.atomic.AtomicBoolean;
import org.bukkit.command.Command;
import org.bukkit.command.CommandSender;
import org.junit.jupiter.api.Test;

class CommandTableTest {

    private static final class Plain extends Command {

        Plain(String name) {
            super(name);
        }

        @Override
        public boolean execute(CommandSender sender, String label, String[] args) {
            return true;
        }
    }

    @Test
    void threadsReadWhileCommandsAreAdded() {
        CommandTable table = new CommandTable();
        AtomicBoolean done = new AtomicBoolean();
        CompletableFuture<Void> reader = CompletableFuture.runAsync(() -> {
            while (!done.get()) {
                table.values().forEach(command -> assertFalse(command.getName().isEmpty()));
            }
        });
        for (int i = 0; i < 20_000; i++) {
            table.put("c" + i % 500, new Plain("c" + i));
            table.remove("c" + i % 499);
        }
        done.set(true);
        reader.join();
    }

    @Test
    void behavesLikeTheMapPluginsExpect() {
        HashMap<String, Command> table = new CommandTable();
        Command one = new Plain("one");
        assertNull(table.put("one", one));
        assertSame(one, table.get("one"));
        assertNull(table.get(null));
        assertFalse(table.containsKey(null));
        assertEquals(1, table.size());
        assertEquals(new HashMap<>(table), table);
        assertTrue(table.values().removeIf(command -> command == one));
        assertTrue(table.isEmpty());
    }
}

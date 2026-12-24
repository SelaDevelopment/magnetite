package dev.magnetite.bridge.server;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import org.junit.jupiter.api.Test;

/** Compares the hook table with the event ids in the documentation. */
class HookTableTest {

    private static final Pattern ROW = Pattern.compile("\\| (\\d+) \\| (\\w+) \\|.*");

    private static Path docs() {
        Path at = Path.of("").toAbsolutePath();
        while (at != null && !Files.exists(at.resolve("docs/src/architecture/jvm-abi.md"))) {
            at = at.getParent();
        }
        return at.resolve("docs/src/architecture/jvm-abi.md");
    }

    @Test
    void theTableMatchesTheDocumentation() throws IOException {
        List<String> all = Files.readAllLines(docs());
        List<String> rows = new ArrayList<>();
        int last = Hooks.FIRST - 1;
        for (String line : all) {
            Matcher row = ROW.matcher(line);
            if (row.matches() && Integer.parseInt(row.group(1)) == last + 1
                    && (last >= Hooks.FIRST || row.group(2).equals("PlayerJump"))) {
                last++;
                rows.add(last + " " + row.group(2).toLowerCase(Locale.ROOT));
            }
        }
        assertEquals(rows, Hooks.all().stream()
                .map(hook -> hook.id() + " " + hook.name().replace("_", "").toLowerCase(Locale.ROOT)).toList());
        assertFalse(Hooks.all().stream().filter(hook -> hook.id() != OwnHooks.OWN_ENTITY)
                .anyMatch(hook -> hook.lists().isEmpty()));
    }
}

package dev.magnetite.bridge.command;

import java.util.Collection;
import java.util.HashMap;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.BiConsumer;
import java.util.function.BiFunction;
import java.util.function.Function;
import org.bukkit.command.Command;
import org.jspecify.annotations.Nullable;

/** The known commands. Every thread may read and change them at any time. */
public final class CommandTable extends HashMap<String, Command> {

    private static final long serialVersionUID = 1L;

    private final transient Map<String, Command> held = new ConcurrentHashMap<>();

    /** Makes an empty table. */
    public CommandTable() {
        super(0);
    }

    @Override
    public int size() {
        return held.size();
    }

    @Override
    public boolean isEmpty() {
        return held.isEmpty();
    }

    @Override
    public @Nullable Command get(@Nullable Object label) {
        return label == null ? null : held.get(label);
    }

    @Override
    public boolean containsKey(@Nullable Object label) {
        return label != null && held.containsKey(label);
    }

    @Override
    public boolean containsValue(@Nullable Object command) {
        return command != null && held.containsValue(command);
    }

    @Override
    public @Nullable Command put(String label, Command command) {
        return held.put(label, command);
    }

    @Override
    public void putAll(Map<? extends String, ? extends Command> commands) {
        held.putAll(commands);
    }

    @Override
    public @Nullable Command remove(@Nullable Object label) {
        return label == null ? null : held.remove(label);
    }

    @Override
    public boolean remove(@Nullable Object label, @Nullable Object command) {
        return label != null && held.remove(label, command);
    }

    @Override
    public void clear() {
        held.clear();
    }

    @Override
    public Set<String> keySet() {
        return held.keySet();
    }

    @Override
    public Collection<Command> values() {
        return held.values();
    }

    @Override
    public Set<Map.Entry<String, Command>> entrySet() {
        return held.entrySet();
    }

    @Override
    public Command getOrDefault(@Nullable Object label, Command other) {
        Command found = get(label);
        return found == null ? other : found;
    }

    @Override
    public @Nullable Command putIfAbsent(String label, Command command) {
        return held.putIfAbsent(label, command);
    }

    @Override
    public boolean replace(String label, Command old, Command command) {
        return held.replace(label, old, command);
    }

    @Override
    public @Nullable Command replace(String label, Command command) {
        return held.replace(label, command);
    }

    @Override
    public @Nullable Command computeIfAbsent(String label, Function<? super String, ? extends Command> make) {
        return held.computeIfAbsent(label, make);
    }

    @Override
    public @Nullable Command computeIfPresent(String label,
            BiFunction<? super String, ? super Command, ? extends Command> change) {
        return held.computeIfPresent(label, change);
    }

    @Override
    public @Nullable Command compute(String label,
            BiFunction<? super String, ? super Command, ? extends Command> change) {
        return held.compute(label, change);
    }

    @Override
    public @Nullable Command merge(String label, Command command,
            BiFunction<? super Command, ? super Command, ? extends Command> change) {
        return held.merge(label, command, change);
    }

    @Override
    public void forEach(BiConsumer<? super String, ? super Command> each) {
        held.forEach(each);
    }

    @Override
    public void replaceAll(BiFunction<? super String, ? super Command, ? extends Command> change) {
        held.replaceAll(change);
    }

    @Override
    public Object clone() {
        return new HashMap<>(held);
    }
}

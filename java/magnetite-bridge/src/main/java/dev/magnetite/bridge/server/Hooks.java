package dev.magnetite.bridge.server;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.function.Supplier;
import org.bukkit.event.Event;
import org.bukkit.event.HandlerList;
import org.jspecify.annotations.Nullable;

/** The events with ids from 155 on. */
public final class Hooks {

    /** The id of the first event in this table. */
    public static final int FIRST = 155;

    static final byte[] NONE = new byte[0];

    private static final List<Hook> ALL = new ArrayList<>();

    static {
        PlayerHooks.add();
        LifeHooks.add();
        BlockHooks.add();
        CookHooks.add();
        MenuHooks.add();
        MobHooks.add();
        DeedHooks.add();
        TouchHooks.add();
        AnimalHooks.add();
        BodyHooks.add();
        CreatureHooks.add();
        RoamHooks.add();
        LoginHooks.add();
        ServerHooks.add();
        WorldHooks.add();
        ProfileHooks.add();
        StateHooks.add();
        OwnHooks.add();
    }

    private Hooks() {
    }

    /** Tells whether an event runs on network or world generation threads. */
    public static boolean onNetwork(int id) {
        return LoginHooks.NETWORK.contains(id) || ServerHooks.NETWORK.contains(id) || WorldHooks.NETWORK.contains(id)
                || ProfileHooks.NETWORK.contains(id) || StateHooks.NETWORK.contains(id);
    }

    /** Builds one event from its payload, calls it and returns the result bytes. */
    @FunctionalInterface
    interface Handler {
        byte[] handle(EventIn in);
    }

    /** One entry of the table. */
    public record Hook(int id, String name, Handler handler, List<Supplier<HandlerList>> lists) {
    }

    /** Adds the next event. */
    @SafeVarargs
    @SuppressWarnings("varargs")
    static void on(int id, String name, Handler handler, Supplier<HandlerList>... lists) {
        if (id != FIRST + ALL.size()) {
            throw new IllegalStateException("The event " + name + " has the id " + id + ", the next is " + (FIRST + ALL.size()));
        }
        ALL.add(new Hook(id, name, handler, List.of(lists)));
    }

    /** Returns every event of the table. */
    public static List<Hook> all() {
        return Collections.unmodifiableList(ALL);
    }

    /** Returns the event of an id. */
    static @Nullable Hook of(int id) {
        int at = id - FIRST;
        return at >= 0 && at < ALL.size() ? ALL.get(at) : null;
    }

    /** Calls an event and returns it. */
    static <E extends Event> E call(EventIn in, E event) {
        in.server.plugins().callEvent(event);
        return event;
    }
}

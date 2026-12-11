package dev.magnetite.papertestlib;

/** Library class that only the plugin loader puts on the class path. */
public final class Greeter {

    private Greeter() {
    }

    /** Builds a greeting. */
    public static String greet(String name) {
        return "hello " + name + " from lib";
    }
}

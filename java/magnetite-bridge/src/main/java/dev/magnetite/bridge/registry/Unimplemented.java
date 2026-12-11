package dev.magnetite.bridge.registry;

/** Builds the not implemented error with the same wording as the generated bases. */
public final class Unimplemented {

    private Unimplemented() {
    }

    /** Creates the not implemented error for a type and method. */
    public static UnsupportedOperationException of(String what) {
        return new UnsupportedOperationException("Magnetite does not implement " + what + " yet");
    }
}

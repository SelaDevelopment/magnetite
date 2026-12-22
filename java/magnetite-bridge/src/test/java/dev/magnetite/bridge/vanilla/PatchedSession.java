package dev.magnetite.bridge.vanilla;

import java.util.List;
import org.junit.platform.launcher.LauncherSession;
import org.junit.platform.launcher.LauncherSessionListener;

/** Patches the Minecraft classes before the search for tests loads them. */
public final class PatchedSession implements LauncherSessionListener {

    @Override
    public void launcherSessionOpened(LauncherSession session) {
        if (Boolean.getBoolean("magnetite.vanilla")) {
            VanillaRuntime.start(List.of());
        }
    }
}

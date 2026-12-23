// Magnetite class under the Paper name plugins look up. Not Paper or Mojang code.
package com.destroystokyo.paper;

import org.bukkit.Bukkit;
import org.jspecify.annotations.Nullable;

/** Tells plugins which version of the server runs. */
public enum VersionHistoryManager {

    /** The only one. */
    INSTANCE;

    private final VersionData data = new VersionData();

    /** Returns the version that runs. */
    public VersionData getVersionData() {
        if (data.current == null) {
            data.current = Bukkit.getVersion();
        }
        return data;
    }

    /** The version that runs and the one before. */
    public static class VersionData {

        private @Nullable String old;
        private @Nullable String current;

        /** Creates empty data. */
        public VersionData() {
        }

        /** Returns the version that ran before. */
        public @Nullable String getOldVersion() {
            return old;
        }

        /** Changes the version that ran before. */
        public void setOldVersion(@Nullable String version) {
            old = version;
        }

        /** Returns the version that runs. */
        public @Nullable String getCurrentVersion() {
            return current;
        }

        /** Changes the version that runs. */
        public void setCurrentVersion(@Nullable String version) {
            current = version;
        }
    }
}

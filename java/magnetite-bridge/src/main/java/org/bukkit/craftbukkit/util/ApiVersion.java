// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.util;

import java.util.Arrays;
import org.bukkit.Bukkit;

/** A version of the Bukkit API. */
public record ApiVersion(int major, int minor, int patch) implements Comparable<ApiVersion> {

    /** The version of this server. */
    public static final ApiVersion CURRENT = getOrCreateVersion(Bukkit.getMinecraftVersion());

    private static final int PARTS = 3;

    /** Reads a version. */
    public static ApiVersion getOrCreateVersion(String version) {
        String[] parts = version.split("\\.");
        if (parts.length < 2 || parts.length > PARTS) {
            throw new IllegalArgumentException("API version string should be of format \"major.minor.patch\" or "
                    + "\"major.minor\" but was " + version);
        }
        int[] numbers = Arrays.copyOf(Arrays.stream(parts).mapToInt(Integer::parseInt).toArray(), PARTS);
        return new ApiVersion(numbers[0], numbers[1], numbers[2]);
    }

    /** Returns the version as text. */
    public String getVersionString() {
        return patch == 0 ? major + "." + minor : major + "." + minor + "." + patch;
    }

    /** Tells whether this version came later. */
    public boolean isNewerThan(ApiVersion other) {
        return compareTo(other) > 0;
    }

    /** Tells whether this version came earlier. */
    public boolean isOlderThan(ApiVersion other) {
        return compareTo(other) < 0;
    }

    /** Tells whether this version did not come earlier. */
    public boolean isNewerThanOrSameAs(ApiVersion other) {
        return compareTo(other) >= 0;
    }

    /** Tells whether this version did not come later. */
    public boolean isOlderThanOrSameAs(ApiVersion other) {
        return compareTo(other) <= 0;
    }

    @Override
    public int compareTo(ApiVersion other) {
        int[] mine = {major, minor, patch};
        return Arrays.compare(mine, new int[] {other.major, other.minor, other.patch});
    }

    @Override
    public String toString() {
        return getVersionString();
    }
}

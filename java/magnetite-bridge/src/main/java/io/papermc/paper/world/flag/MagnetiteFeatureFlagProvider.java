// Magnetite's own feature flag service. Not Mojang code.
package io.papermc.paper.world.flag;

import java.util.Set;
import org.bukkit.FeatureFlag;
import org.bukkit.GameRule;

/** Tells which feature flags a registry entry needs. */
public final class MagnetiteFeatureFlagProvider implements FeatureFlagProvider {

    /** Creates the service. Called by the service loader. */
    public MagnetiteFeatureFlagProvider() {
    }

    @Override
    public Set<FeatureFlag> requiredFeatures(FeatureDependant dependant) {
        return dependant instanceof GameRule<?> ? Set.of() : Set.of(FeatureFlag.VANILLA);
    }
}

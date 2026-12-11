package io.papermc.paper.datacomponent.item.blocksattacks;

import com.google.common.base.Preconditions;
import io.papermc.paper.registry.set.RegistryKeySet;
import org.bukkit.damage.DamageType;
import org.jspecify.annotations.Nullable;

/** Paper blocks attacks service. */
public final class MagnetiteBlocksAttacksTypes implements BlocksAttacksBridge {

    /** Creates the service. Called by the service loader. */
    public MagnetiteBlocksAttacksTypes() {
    }

    record Reduction(@Nullable RegistryKeySet<DamageType> type, float horizontalBlockingAngle, float base, float factor)
            implements DamageReduction {
    }

    record DamageFunction(float threshold, float base, float factor) implements ItemDamageFunction {
        @Override
        public int damageToApply(float damage) {
            // Like ItemDamageFunction apply, damage under the threshold wears nothing.
            return damage < threshold ? 0 : (int) Math.floor(base + factor * damage);
        }
    }

    static final class ReductionBuilder implements DamageReduction.Builder {
        private @Nullable RegistryKeySet<DamageType> type;
        private float horizontalBlockingAngle = 90.0F;
        private float base;
        private float factor = 1.0F;

        @Override
        public DamageReduction.Builder type(RegistryKeySet<DamageType> type) {
            this.type = type;
            return this;
        }

        @Override
        public DamageReduction.Builder horizontalBlockingAngle(float horizontalBlockingAngle) {
            Preconditions.checkArgument(horizontalBlockingAngle > 0, "horizontalBlockingAngle must be positive");
            this.horizontalBlockingAngle = horizontalBlockingAngle;
            return this;
        }

        @Override
        public DamageReduction.Builder base(float base) {
            this.base = base;
            return this;
        }

        @Override
        public DamageReduction.Builder factor(float factor) {
            this.factor = factor;
            return this;
        }

        @Override
        public DamageReduction build() {
            return new Reduction(type, horizontalBlockingAngle, base, factor);
        }
    }

    static final class DamageFunctionBuilder implements ItemDamageFunction.Builder {
        private float threshold = 1.0F;
        private float base;
        private float factor = 1.0F;

        @Override
        public ItemDamageFunction.Builder threshold(float threshold) {
            Preconditions.checkArgument(threshold >= 0, "threshold must be non-negative");
            this.threshold = threshold;
            return this;
        }

        @Override
        public ItemDamageFunction.Builder base(float base) {
            this.base = base;
            return this;
        }

        @Override
        public ItemDamageFunction.Builder factor(float factor) {
            this.factor = factor;
            return this;
        }

        @Override
        public ItemDamageFunction build() {
            return new DamageFunction(threshold, base, factor);
        }
    }

    @Override
    public DamageReduction.Builder blocksAttacksDamageReduction() {
        return new ReductionBuilder();
    }

    @Override
    public ItemDamageFunction.Builder blocksAttacksItemDamageFunction() {
        return new DamageFunctionBuilder();
    }
}

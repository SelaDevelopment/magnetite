package dev.magnetite.bridge.entity;

import static dev.magnetite.bridge.entity.MobState.block;
import static dev.magnetite.bridge.entity.MobState.blockText;
import static dev.magnetite.bridge.entity.MobState.bool;
import static dev.magnetite.bridge.entity.MobState.flag;
import static dev.magnetite.bridge.entity.MobState.integer;
import static dev.magnetite.bridge.entity.MobState.keyed;
import static dev.magnetite.bridge.entity.MobState.local;
import static dev.magnetite.bridge.entity.MobState.named;
import static dev.magnetite.bridge.entity.MobState.num;
import static dev.magnetite.bridge.entity.MobState.on;
import static dev.magnetite.bridge.entity.MobState.ordinal;
import static dev.magnetite.bridge.entity.MobState.place;
import static dev.magnetite.bridge.entity.MobState.put;
import static dev.magnetite.bridge.entity.MobState.putLocal;
import static dev.magnetite.bridge.entity.MobState.real;
import static dev.magnetite.bridge.entity.MobState.text;
import static dev.magnetite.bridge.entity.SpeciesCommon.kind;

import io.papermc.paper.entity.SchoolableFish;
import io.papermc.paper.potion.SuspiciousEffectEntry;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.world.WeatheringCopperState;
import java.util.ArrayList;
import java.util.List;
import java.util.Objects;
import net.kyori.adventure.util.TriState;
import org.bukkit.Bukkit;
import org.bukkit.DyeColor;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.entity.AbstractHorse;
import org.bukkit.entity.Allay;
import org.bukkit.entity.Armadillo;
import org.bukkit.entity.Axolotl;
import org.bukkit.entity.Bat;
import org.bukkit.entity.Bee;
import org.bukkit.entity.Camel;
import org.bukkit.entity.Cat;
import org.bukkit.entity.ChestedHorse;
import org.bukkit.entity.Chicken;
import org.bukkit.entity.CopperGolem;
import org.bukkit.entity.Cow;
import org.bukkit.entity.Dolphin;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Fox;
import org.bukkit.entity.Frog;
import org.bukkit.entity.GlowSquid;
import org.bukkit.entity.Goat;
import org.bukkit.entity.Horse;
import org.bukkit.entity.IronGolem;
import org.bukkit.entity.Llama;
import org.bukkit.entity.MushroomCow;
import org.bukkit.entity.Ocelot;
import org.bukkit.entity.Panda;
import org.bukkit.entity.Parrot;
import org.bukkit.entity.Pig;
import org.bukkit.entity.PolarBear;
import org.bukkit.entity.PufferFish;
import org.bukkit.entity.Rabbit;
import org.bukkit.entity.Salmon;
import org.bukkit.entity.SkeletonHorse;
import org.bukkit.entity.Sniffer;
import org.bukkit.entity.Snowman;
import org.bukkit.entity.Strider;
import org.bukkit.entity.Tadpole;
import org.bukkit.entity.TropicalFish;
import org.bukkit.entity.Turtle;
import org.bukkit.entity.Wolf;
import org.bukkit.entity.ZombieNautilus;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.jspecify.annotations.Nullable;

/** The species methods of animals, golems and other passive mobs. */
final class SpeciesAnimals {

    // Vanilla rabbit type ids in the order of Rabbit.Type.
    private static final int[] RABBITS = {0, 1, 2, 3, 4, 5, 99};

    private SpeciesAnimals() {
    }

    static void register() {
        wolvesAndCats();
        horses();
        fox();
        bee();
        panda();
        smallAnimals();
        fish();
        others();
    }

    @SuppressWarnings("deprecation")
    private static void wolvesAndCats() {
        keyed(Wolf.class, "getVariant", "setVariant", "variant", RegistryKey.WOLF_VARIANT);
        keyed(Wolf.class, "getSoundVariant", "setSoundVariant", "sound_variant", RegistryKey.WOLF_SOUND_VARIANT);
        bool(Wolf.class, "isAngry", "setAngry", "angry");
        bool(Wolf.class, "isInterested", "setInterested", "interested");
        bool(Wolf.class, "isWet", null, "wet");
        on(Wolf.class, "getTailAngle", 0, (id, s, a) -> real(id, "tail_angle", Math.PI / 5));
        keyed(Cat.class, "getCatType", "setCatType", "variant", RegistryKey.CAT_VARIANT);
        keyed(Cat.class, "getSoundVariant", "setSoundVariant", "sound_variant", RegistryKey.CAT_SOUND_VARIANT);
        bool(Cat.class, "isLyingDown", "setLyingDown", "lying");
        bool(Cat.class, "isHeadUp", "setHeadUp", "relaxed");
        bool(Ocelot.class, "isTrusting", "setTrusting", "trusting");
        on(Ocelot.class, "getCatType", 0, (id, s, a) -> Ocelot.Type.WILD_OCELOT);
        on(Ocelot.class, "setCatType", 1, (id, s, a) -> {
            throw new UnsupportedOperationException("Cats are now a different entity!");
        });
    }

    private static @Nullable Object horseColors(int id, @Nullable Object color, @Nullable Object style) {
        int v = (int) num(id, "horse_variant", 0);
        int c = color instanceof Horse.Color hc ? hc.ordinal() : v & 0xff;
        int s = style instanceof Horse.Style hs ? hs.ordinal() : (v >> 8) & 0xff;
        return put(id, "horse_variant", c | s << 8);
    }

    @SuppressWarnings("deprecation")
    private static Horse.Variant horseVariant(Object self) {
        return switch (kind(self)) {
            case "donkey" -> Horse.Variant.DONKEY;
            case "mule" -> Horse.Variant.MULE;
            case "zombie_horse" -> Horse.Variant.UNDEAD_HORSE;
            case "skeleton_horse" -> Horse.Variant.SKELETON_HORSE;
            case "llama", "trader_llama" -> Horse.Variant.LLAMA;
            case "camel", "camel_husk" -> Horse.Variant.CAMEL;
            default -> Horse.Variant.HORSE;
        };
    }

    private static @Nullable Llama llama(Object id) {
        return id instanceof Integer i && MobState.entity(i) instanceof Llama l ? l : null;
    }

    private static void horses() {
        on(Horse.class, "getColor", 0, (id, s, a) -> {
            int v = (int) num(id, "horse_variant", 0);
            return Horse.Color.values()[Math.min(v & 0xff, Horse.Color.values().length - 1)];
        });
        on(Horse.class, "setColor", 1, (id, s, a) -> horseColors(id, Objects.requireNonNull(a[0], "color"), null));
        on(Horse.class, "getStyle", 0, (id, s, a) -> {
            int v = (int) num(id, "horse_variant", 0);
            return Horse.Style.values()[Math.min((v >> 8) & 0xff, Horse.Style.values().length - 1)];
        });
        on(Horse.class, "setStyle", 1, (id, s, a) -> horseColors(id, null, Objects.requireNonNull(a[0], "style")));
        on(Horse.class, "isCarryingChest", 0, (id, s, a) -> false);
        on(Horse.class, "setCarryingChest", 1, (id, s, a) -> {
            throw new UnsupportedOperationException("Not supported.");
        });
        Class<?> h = AbstractHorse.class;
        on(h, "getDomestication", 0, (id, s, a) -> num(id, "domestication", 0));
        on(h, "setDomestication", 1, (id, s, a) -> {
            int value = (Integer) a[0];
            long max = num(id, "max_domestication", 100);
            if (value < 0 || value > max) {
                throw new IllegalArgumentException("Domestication level (" + value
                        + ") must be between 0 and max domestication level (" + max + ") (inclusive)");
            }
            return put(id, "domestication", value);
        });
        on(h, "getMaxDomestication", 0, (id, s, a) -> num(id, "max_domestication", 100));
        on(h, "setMaxDomestication", 1, (id, s, a) -> {
            if ((Integer) a[0] <= 0) {
                throw new IllegalArgumentException("Max domestication (" + a[0] + ") must be greater than zero");
            }
            return put(id, "max_domestication", a[0]);
        });
        on(h, "getJumpStrength", 0, (id, s, a) -> real(id, "jump_strength", 0.7));
        on(h, "setJumpStrength", 1, (id, s, a) -> {
            if ((Double) a[0] < 0) {
                throw new IllegalArgumentException("Jump strength (" + a[0] + ") cannot be less than zero");
            }
            return put(id, "jump_strength", a[0]);
        });
        on(h, "getVariant", 0, (id, s, a) -> horseVariant(s));
        on(h, "setVariant", 1, (id, s, a) -> {
            throw new UnsupportedOperationException("Not supported.");
        });
        // Like Paper, eating grass and eating hay are the one eating flag, eating is the open mouth.
        bool(h, "isEatingHaystack", "setEatingHaystack", "eating_haystack");
        bool(h, "isEatingGrass", "setEatingGrass", "eating_haystack");
        bool(h, "isRearing", "setRearing", "rearing");
        bool(h, "isEating", "setEating", "mouth_open");
        bool(ChestedHorse.class, "isCarryingChest", "setCarryingChest", "carrying_chest");
        ordinal(Llama.class, "getColor", "setColor", "variant", Llama.Color.class);
        on(Llama.class, "getStrength", 0, (id, s, a) -> num(id, "strength", 1));
        on(Llama.class, "setStrength", 1, (id, s, a) -> {
            int strength = (Integer) a[0];
            if (strength < 1 || strength > 5) {
                throw new IllegalArgumentException("strength must be [1,5]");
            }
            return put(id, "strength", strength);
        });
        // A caravan is a link between two llamas that no save keeps, like vanilla.
        on(Llama.class, "getCaravanHead", 0, (id, s, a) -> llama(local(id, "caravan_head", -1)));
        on(Llama.class, "getCaravanTail", 0, (id, s, a) -> llama(local(id, "caravan_tail", -1)));
        on(Llama.class, "hasCaravanTail", 0, (id, s, a) -> llama(local(id, "caravan_tail", -1)) != null);
        on(Llama.class, "inCaravan", 0, (id, s, a) -> llama(local(id, "caravan_head", -1)) != null);
        on(Llama.class, "joinCaravan", 1, (id, s, a) -> {
            Llama head = (Llama) Objects.requireNonNull(a[0], "llama");
            putLocal(id, "caravan_head", head.getEntityId());
            return putLocal(head.getEntityId(), "caravan_tail", id);
        });
        on(Llama.class, "leaveCaravan", 0, (id, s, a) -> {
            Object head = local(id, "caravan_head", -1);
            if (head instanceof Integer i && i >= 0) {
                putLocal(i, "caravan_tail", null);
            }
            return putLocal(id, "caravan_head", null);
        });
        bool(SkeletonHorse.class, "isTrapped", "setTrapped", "trap");
        integer(SkeletonHorse.class, "getTrapTime", "setTrapTime", "trap_time", 0);
        bool(Camel.class, "isDashing", "setDashing", "dashing");
    }

    private static void fox() {
        named(Fox.class, "getFoxType", "setFoxType", "variant", Fox.Type.class);
        bool(Fox.class, "isCrouching", "setCrouching", "crouching");
        bool(Fox.class, "isInterested", "setInterested", "interested");
        bool(Fox.class, "isLeaping", "setLeaping", "leaping");
        bool(Fox.class, "isDefending", "setDefending", "defending");
        bool(Fox.class, "isFaceplanted", "setFaceplanted", "faceplanted");
        bool(Fox.class, "isSleeping", "setSleeping", "sleeping");
        on(Fox.class, "getFirstTrustedPlayer", 0, (id, s, a) -> MobState.tamer(MobState.uuid(text(id, "trusted_0"))));
        on(Fox.class, "getSecondTrustedPlayer", 0,
                (id, s, a) -> MobState.tamer(MobState.uuid(text(id, "trusted_1"))));
        on(Fox.class, "setFirstTrustedPlayer", 1, (id, s, a) -> {
            if (a[0] == null && !text(id, "trusted_1").isEmpty()) {
                throw new IllegalStateException("Must remove second trusted player first");
            }
            return put(id, "trusted_0", SpeciesCommon.uuidText(a[0]));
        });
        on(Fox.class, "setSecondTrustedPlayer", 1, (id, s, a) -> {
            if (a[0] != null && text(id, "trusted_0").isEmpty()) {
                throw new IllegalStateException("Must add first trusted player first");
            }
            return put(id, "trusted_1", SpeciesCommon.uuidText(a[0]));
        });
    }

    private static void bee() {
        place(Bee.class, "getHive", "setHive", "hive");
        place(Bee.class, "getFlower", "setFlower", "flower");
        bool(Bee.class, "hasNectar", "setHasNectar", "nectar");
        bool(Bee.class, "hasStung", "setHasStung", "has_stung");
        integer(Bee.class, "getAnger", "setAnger", "anger", 0);
        integer(Bee.class, "getCannotEnterHiveTicks", "setCannotEnterHiveTicks", "cannot_enter_hive_ticks", 0);
        integer(Bee.class, "getTicksSincePollination", "setTicksSincePollination", "ticks_since_pollination", 0);
        integer(Bee.class, "getCropsGrownSincePollination", "setCropsGrownSincePollination", "crops_grown", 0);
        on(Bee.class, "getTimeSinceSting", 0, (id, s, a) -> local(id, "time_since_sting", 0));
        on(Bee.class, "setTimeSinceSting", 1, (id, s, a) -> {
            if ((Integer) a[0] < 0) {
                throw new IllegalArgumentException("time must be non-negative");
            }
            return putLocal(id, "time_since_sting", a[0]);
        });
        on(Bee.class, "getRollingOverride", 0, (id, s, a) -> local(id, "rolling_override", TriState.NOT_SET));
        on(Bee.class, "setRollingOverride", 1, (id, s, a) -> {
            TriState t = Objects.requireNonNull((TriState) a[0], "rolling");
            putLocal(id, "rolling_override", t);
            Boolean on = t.toBoolean();
            return on == null ? null : put(id, "rolling", on);
        });
        on(Bee.class, "isRolling", 0, (id, s, a) -> {
            Boolean forced = ((TriState) local(id, "rolling_override", TriState.NOT_SET)).toBoolean();
            return forced != null ? forced : flag(id, "rolling");
        });
    }

    private static void panda() {
        Class<?> p = Panda.class;
        named(p, "getMainGene", "setMainGene", "main_gene", Panda.Gene.class);
        named(p, "getHiddenGene", "setHiddenGene", "hidden_gene", Panda.Gene.class);
        on(p, "getCombinedGene", 0, (id, s, a) -> {
            Panda panda = (Panda) s;
            Panda.Gene main = panda.getMainGene();
            Panda.Gene hidden = panda.getHiddenGene();
            // Like Panda.Gene getVariantFromGenes, a recessive gene shows only when doubled.
            if (!main.isRecessive()) {
                return main;
            }
            return main == hidden ? main : Panda.Gene.NORMAL;
        });
        integer(p, "getUnhappyTicks", "setUnhappyTicks", "unhappy_ticks", 0);
        integer(p, "getSneezeTicks", "setSneezeTicks", "sneeze_ticks", 0);
        integer(p, "getEatingTicks", "setEatingTicks", "eat_ticks", 0);
        on(p, "isEating", 0, (id, s, a) -> num(id, "eat_ticks", 0) > 0);
        on(p, "setEating", 1, (id, s, a) -> put(id, "eat_ticks", (Boolean) a[0] ? 1 : 0));
        on(p, "isSneezing", 0, (id, s, a) -> flag(id, "sneezing"));
        on(p, "setSneezing", 1, (id, s, a) -> {
            put(id, "sneezing", a[0]);
            return (Boolean) a[0] ? null : put(id, "sneeze_ticks", 0);
        });
        bool(p, "isRolling", "setRolling", "rolling");
        bool(p, "isOnBack", "setOnBack", "on_back");
        on(p, "isScared", 0, (id, s, a) -> ((Entity) s).getWorld().isThundering() && !((Entity) s).isInWater());
    }

    private static void smallAnimals() {
        on(Rabbit.class, "getRabbitType", 0, (id, s, a) -> {
            long v = num(id, "variant", 0);
            for (int i = 0; i < RABBITS.length; i++) {
                if (RABBITS[i] == v) {
                    return Rabbit.Type.values()[i];
                }
            }
            return Rabbit.Type.BROWN;
        });
        on(Rabbit.class, "setRabbitType", 1,
                (id, s, a) -> put(id, "variant", RABBITS[((Rabbit.Type) Objects.requireNonNull(a[0])).ordinal()]));
        integer(Rabbit.class, "getMoreCarrotTicks", "setMoreCarrotTicks", "more_carrot_ticks", 0);
        ordinal(Parrot.class, "getVariant", "setVariant", "variant", Parrot.Variant.class);
        // Parrots dance to a nearby jukebox, which this server does not simulate.
        on(Parrot.class, "isDancing", 0, (id, s, a) -> false);
        ordinal(Axolotl.class, "getVariant", "setVariant", "variant", Axolotl.Variant.class);
        bool(Axolotl.class, "isPlayingDead", "setPlayingDead", "playing_dead");
        keyed(Frog.class, "getVariant", "setVariant", "variant", RegistryKey.FROG_VARIANT);
        on(Frog.class, "getTongueTarget", 0, (id, s, a) -> MobState.entity(num(id, "tongue_target", -1)));
        on(Frog.class, "setTongueTarget", 1,
                (id, s, a) -> put(id, "tongue_target", a[0] == null ? -1 : ((Entity) a[0]).getEntityId()));
        bool(Goat.class, "hasLeftHorn", "setLeftHorn", "left_horn");
        bool(Goat.class, "hasRightHorn", "setRightHorn", "right_horn");
        bool(Goat.class, "isScreaming", "setScreaming", "screaming");
        on(Goat.class, "ram", 1, (id, s, a) -> {
            Entity victim = (Entity) Objects.requireNonNull(a[0], "entity");
            MobState.act(id, "ram", victim.getEntityId());
            return null;
        });
        bool(PolarBear.class, "isStanding", "setStanding", "standing");
        place(Turtle.class, "getHome", "setHome", "home");
        bool(Turtle.class, "hasEgg", "setHasEgg", "has_egg");
        bool(Turtle.class, "isLayingEgg", null, "laying_egg");
        bool(Turtle.class, "isGoingHome", null, "going_home");
        integer(Dolphin.class, "getMoistness", "setMoistness", "moistness", 2400);
        bool(Dolphin.class, "hasFish", "setHasFish", "got_fish");
        // The treasure a dolphin leads to is not saved, like vanilla treasurePos.
        on(Dolphin.class, "getTreasureLocation", 0, (id, s, a) -> {
            int[] p = block((String) local(id, "treasure", ""));
            return p == null ? null : new Location(((Entity) s).getWorld(), p[0], p[1], p[2]);
        });
        on(Dolphin.class, "setTreasureLocation", 1, (id, s, a) -> putLocal(id, "treasure", blockText((Location) a[0])));
        keyed(Pig.class, "getVariant", "setVariant", "variant", RegistryKey.PIG_VARIANT);
        keyed(Pig.class, "getSoundVariant", "setSoundVariant", "sound_variant", RegistryKey.PIG_SOUND_VARIANT);
        keyed(Cow.class, "getVariant", "setVariant", "variant", RegistryKey.COW_VARIANT);
        keyed(Cow.class, "getSoundVariant", "setSoundVariant", "sound_variant", RegistryKey.COW_SOUND_VARIANT);
        keyed(Chicken.class, "getVariant", "setVariant", "variant", RegistryKey.CHICKEN_VARIANT);
        keyed(Chicken.class, "getSoundVariant", "setSoundVariant", "sound_variant",
                RegistryKey.CHICKEN_SOUND_VARIANT);
        integer(Chicken.class, "getEggLayTime", "setEggLayTime", "egg_lay_time", 6000);
        bool(Chicken.class, "isChickenJockey", "setIsChickenJockey", "chicken_jockey");
        keyed(ZombieNautilus.class, "getVariant", "setVariant", "variant", RegistryKey.ZOMBIE_NAUTILUS_VARIANT);
        mooshroom();
        bool(Strider.class, "isShivering", "setShivering", "shivering");
        integer(GlowSquid.class, "getDarkTicksRemaining", "setDarkTicksRemaining", "dark_ticks", 0);
        on(Bat.class, "isAwake", 0, (id, s, a) -> !flag(id, "resting"));
        on(Bat.class, "setAwake", 1, (id, s, a) -> put(id, "resting", !(Boolean) a[0]));
        // Where a bat flies is not saved, like vanilla targetPosition.
        on(Bat.class, "getTargetLocation", 0, (id, s, a) -> {
            int[] p = block((String) local(id, "target", ""));
            return p == null ? null : new Location(((Entity) s).getWorld(), p[0], p[1], p[2]);
        });
        on(Bat.class, "setTargetLocation", 1, (id, s, a) -> putLocal(id, "target", blockText((Location) a[0])));
    }

    private static List<SuspiciousEffectEntry> stew(int id) {
        List<SuspiciousEffectEntry> out = new ArrayList<>();
        for (String rec : text(id, "stew_effects").split(";")) {
            int comma = rec.lastIndexOf(',');
            if (comma < 0) {
                continue;
            }
            NamespacedKey k = NamespacedKey.fromString(rec.substring(0, comma));
            PotionEffectType type = k == null ? null : Registry.MOB_EFFECT.get(k);
            if (type != null) {
                out.add(SuspiciousEffectEntry.create(type, Integer.parseInt(rec.substring(comma + 1))));
            }
        }
        return out;
    }

    private static @Nullable Object setStew(int id, List<SuspiciousEffectEntry> list) {
        StringBuilder b = new StringBuilder();
        for (SuspiciousEffectEntry e : list) {
            b.append(b.isEmpty() ? "" : ";").append(e.effect().getKey()).append(',').append(e.duration());
        }
        return put(id, "stew_effects", b.toString());
    }

    // Adds an effect for the next stew, like CraftMushroomCow addEffectToNextStew.
    private static boolean addStew(int id, SuspiciousEffectEntry entry, boolean overwrite) {
        List<SuspiciousEffectEntry> list = stew(id);
        boolean has = list.stream().anyMatch(e -> e.effect().equals(entry.effect()));
        if (has && !overwrite) {
            return false;
        }
        list.removeIf(e -> e.effect().equals(entry.effect()));
        list.add(entry);
        setStew(id, list);
        return true;
    }

    private static void mooshroom() {
        Class<?> m = MushroomCow.class;
        named(m, "getVariant", "setVariant", "variant", MushroomCow.Variant.class);
        on(m, "getStewEffects", 0, (id, s, a) -> List.copyOf(stew(id)));
        @SuppressWarnings("unchecked")
        MobState.Call setter = (id, s, a) -> setStew(id, new ArrayList<>((List<SuspiciousEffectEntry>) a[0]));
        on(m, "setStewEffects", 1, setter);
        on(m, "getEffectsForNextStew", 0, (id, s, a) -> {
            List<PotionEffect> out = new ArrayList<>();
            for (SuspiciousEffectEntry e : stew(id)) {
                out.add(new PotionEffect(e.effect(), e.duration(), 0));
            }
            return out;
        });
        on(m, "addEffectToNextStew", 2, (id, s, a) -> {
            SuspiciousEffectEntry entry = a[0] instanceof PotionEffect p
                    ? SuspiciousEffectEntry.create(p.getType(), p.getDuration()) : (SuspiciousEffectEntry) a[0];
            return addStew(id, Objects.requireNonNull(entry, "effect"), (Boolean) a[1]);
        });
        on(m, "removeEffectFromNextStew", 1, (id, s, a) -> {
            List<SuspiciousEffectEntry> list = stew(id);
            boolean removed = list.removeIf(e -> e.effect().equals(a[0]));
            if (removed) {
                setStew(id, list);
            }
            return removed;
        });
        on(m, "hasEffectForNextStew", 1, (id, s, a) -> stew(id).stream().anyMatch(e -> e.effect().equals(a[0])));
        on(m, "hasEffectsForNextStew", 0, (id, s, a) -> !stew(id).isEmpty());
        on(m, "clearEffectsForNextStew", 0, (id, s, a) -> put(id, "stew_effects", ""));
    }

    // Like vanilla TropicalFish packVariant, the pattern in the low bits and the colors above.
    private static int packed(TropicalFish.Pattern pattern, DyeColor body, DyeColor patternColor) {
        int size = pattern.ordinal() / 6;
        int index = pattern.ordinal() % 6;
        return (size | index << 8) & 0xffff | (body.ordinal() & 0xff) << 16 | (patternColor.ordinal() & 0xff) << 24;
    }

    private static int fishVariant(int id) {
        return (int) num(id, "variant", 0);
    }

    private static TropicalFish.Pattern pattern(int v) {
        int size = v & 0xff;
        int index = (v >> 8) & 0xff;
        int ordinal = Math.min(size, 1) * 6 + Math.min(index, 5);
        return TropicalFish.Pattern.values()[ordinal];
    }

    private static DyeColor dye(int value) {
        return DyeColor.values()[value & 15];
    }

    private static void fish() {
        Class<?> t = TropicalFish.class;
        on(t, "getPattern", 0, (id, s, a) -> pattern(fishVariant(id)));
        on(t, "getBodyColor", 0, (id, s, a) -> dye(fishVariant(id) >> 16));
        on(t, "getPatternColor", 0, (id, s, a) -> dye(fishVariant(id) >> 24));
        on(t, "setPattern", 1, (id, s, a) -> {
            int v = fishVariant(id);
            return put(id, "variant", packed((TropicalFish.Pattern) a[0], dye(v >> 16), dye(v >> 24)));
        });
        on(t, "setBodyColor", 1, (id, s, a) -> {
            int v = fishVariant(id);
            return put(id, "variant", packed(pattern(v), (DyeColor) a[0], dye(v >> 24)));
        });
        on(t, "setPatternColor", 1, (id, s, a) -> {
            int v = fishVariant(id);
            return put(id, "variant", packed(pattern(v), dye(v >> 16), (DyeColor) a[0]));
        });
        integer(PufferFish.class, "getPuffState", "setPuffState", "puff_state", 0);
        named(Salmon.class, "getVariant", "setVariant", "variant", Salmon.Variant.class);
        // Schools are links that no save keeps, like vanilla AbstractSchoolingFish.
        Class<?> f = SchoolableFish.class;
        on(f, "getMaxSchoolSize", 0, (id, s, a) -> s instanceof Salmon ? 5 : 4);
        on(f, "getSchoolSize", 0, (id, s, a) -> local(id, "school_size", 1));
        on(f, "getSchoolLeader", 0, (id, s, a) -> {
            Object leader = local(id, "school_leader", -1);
            return leader instanceof Integer i && MobState.entity(i) instanceof SchoolableFish l ? l : null;
        });
        on(f, "startFollowing", 1, (id, s, a) -> {
            SchoolableFish leader = (SchoolableFish) Objects.requireNonNull(a[0], "fish");
            stopFollowing(id);
            int lid = leader.getEntityId();
            putLocal(lid, "school_size", (Integer) local(lid, "school_size", 1) + 1);
            return putLocal(id, "school_leader", lid);
        });
        on(f, "stopFollowing", 0, (id, s, a) -> stopFollowing(id));
        on(Tadpole.class, "getAge", 0, (id, s, a) -> num(id, "age", 0));
        on(Tadpole.class, "setAge", 1, (id, s, a) -> put(id, "age", a[0]));
        bool(Tadpole.class, "getAgeLock", "setAgeLock", "age_locked");
    }

    private static @Nullable Object stopFollowing(int id) {
        Object leader = local(id, "school_leader", -1);
        if (leader instanceof Integer lid && lid >= 0) {
            putLocal(lid, "school_size", Math.max(1, (Integer) local(lid, "school_size", 1) - 1));
        }
        return putLocal(id, "school_leader", null);
    }

    private static void others() {
        on(Snowman.class, "isDerp", 0, (id, s, a) -> !flag(id, "pumpkin"));
        on(Snowman.class, "setDerp", 1, (id, s, a) -> put(id, "pumpkin", !(Boolean) a[0]));
        bool(IronGolem.class, "isPlayerCreated", "setPlayerCreated", "player_created");
        ordinal(CopperGolem.class, "getWeatheringState", "setWeatheringState", "weather",
                WeatheringCopperState.class);
        ordinal(CopperGolem.class, "getGolemState", "setGolemState", "golem_state", CopperGolem.State.class);
        on(CopperGolem.class, "getOxidizing", 0, (id, s, a) -> {
            long t = num(id, "next_weather", -1);
            return t == -2 ? CopperGolem.Oxidizing.waxed()
                    : t < 0 ? CopperGolem.Oxidizing.unset() : CopperGolem.Oxidizing.atTime(t);
        });
        on(CopperGolem.class, "setOxidizing", 1, (id, s, a) -> {
            Object o = Objects.requireNonNull(a[0], "oxidizing");
            long t = o instanceof CopperGolem.Oxidizing.AtTime at ? at.time()
                    : o instanceof CopperGolem.Oxidizing.Waxed ? -2 : -1;
            return put(id, "next_weather", t);
        });
        ordinal(Sniffer.class, "getState", "setState", "state", Sniffer.State.class);
        on(Sniffer.class, "canDig", 0, (id, s, a) -> MobState.act(id, "can_dig", null) instanceof Long l && l != 0);
        on(Sniffer.class, "findPossibleDigLocation", 0, (id, s, a) -> {
            int[] p = MobState.act(id, "dig_spot", null) instanceof String t ? MobState.block(t) : null;
            return p == null ? null : new Location(((Entity) s).getWorld(), p[0], p[1], p[2]);
        });
        on(Sniffer.class, "getExploredLocations", 0, (id, s, a) -> {
            List<Location> out = new ArrayList<>();
            for (String rec : text(id, "explored").split(";")) {
                int[] p = block(rec);
                if (p != null) {
                    out.add(new Location(((Entity) s).getWorld(), p[0], p[1], p[2]));
                }
            }
            return out;
        });
        on(Sniffer.class, "addExploredLocation", 1, (id, s, a) -> explore(id, s, (Location) a[0], true));
        on(Sniffer.class, "removeExploredLocation", 1, (id, s, a) -> explore(id, s, (Location) a[0], false));
        ordinal(Armadillo.class, "getState", null, "state", Armadillo.State.class);
        on(Armadillo.class, "rollUp", 0, (id, s, a) -> MobState.act(id, "roll_up", null));
        on(Armadillo.class, "rollOut", 0, (id, s, a) -> MobState.act(id, "roll_out", null));
        allay();
        SpeciesMannequin.register();
    }

    // Adds or removes an explored spot in the world of the sniffer, like storeExploredPosition.
    private static @Nullable Object explore(int id, Object self, Location at, boolean add) {
        if (at.getWorld() != null && !at.getWorld().equals(((Entity) self).getWorld())) {
            return null;
        }
        String spot = blockText(at);
        StringBuilder b = new StringBuilder();
        String dim = "0";
        for (String rec : text(id, "explored").split(";")) {
            if (rec.isEmpty()) {
                continue;
            }
            int last = rec.lastIndexOf(',');
            dim = rec.substring(last + 1);
            if (!rec.substring(0, last).equals(spot)) {
                b.append(b.isEmpty() ? "" : ";").append(rec);
            }
        }
        if (add) {
            b.append(b.isEmpty() ? "" : ";").append(spot).append(',').append(dim(self, dim));
        }
        return put(id, "explored", b.toString());
    }

    private static String dim(Object self, String fallback) {
        List<World> worlds = Bukkit.getWorlds();
        int i = worlds.indexOf(((Entity) self).getWorld());
        return i < 0 ? fallback : Integer.toString(i);
    }

    private static void allay() {
        Class<?> c = Allay.class;
        bool(c, "isDancing", null, "dancing");
        on(c, "startDancing", 0, (id, s, a) -> put(id, "dancing", true));
        on(c, "startDancing", 1, (id, s, a) -> {
            Location at = Objects.requireNonNull((Location) a[0], "location");
            if (at.getBlock().getType() != Material.JUKEBOX) {
                throw new IllegalArgumentException("The location must be a jukebox");
            }
            put(id, "jukebox", blockText(at));
            return put(id, "dancing", true);
        });
        on(c, "stopDancing", 0, (id, s, a) -> put(id, "dancing", false));
        place(c, "getJukebox", null, "jukebox");
        bool(c, "canDuplicate", "setCanDuplicate", "can_duplicate");
        integer(c, "getDuplicationCooldown", "setDuplicationCooldown", "duplication_cooldown", 0);
        on(c, "resetDuplicationCooldown", 0, (id, s, a) -> put(id, "duplication_cooldown", 6000));
        on(c, "duplicateAllay", 0, (id, s, a) -> {
            Object made = MobState.act(id, "duplicate", null);
            return made instanceof Number n && MobState.entity(n.longValue()) instanceof Allay copy ? copy : null;
        });
    }
}

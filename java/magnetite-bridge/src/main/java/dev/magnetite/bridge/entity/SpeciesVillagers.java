package dev.magnetite.bridge.entity;

import static dev.magnetite.bridge.entity.MobState.integer;
import static dev.magnetite.bridge.entity.MobState.local;
import static dev.magnetite.bridge.entity.MobState.num;
import static dev.magnetite.bridge.entity.MobState.on;
import static dev.magnetite.bridge.entity.MobState.place;
import static dev.magnetite.bridge.entity.MobState.put;
import static dev.magnetite.bridge.entity.MobState.putLocal;
import static dev.magnetite.bridge.entity.MobState.text;

import com.destroystokyo.paper.entity.villager.Reputation;
import com.destroystokyo.paper.entity.villager.ReputationType;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.inventory.ItemCodec;
import java.util.ArrayList;
import java.util.Collections;
import java.util.EnumMap;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;
import java.util.UUID;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.entity.AbstractVillager;
import org.bukkit.entity.Entity;
import org.bukkit.entity.HumanEntity;
import org.bukkit.entity.Villager;
import org.bukkit.entity.WanderingTrader;
import org.bukkit.entity.ZombieVillager;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.MerchantRecipe;
import org.jspecify.annotations.Nullable;

/** Villagers, wandering traders and their offers, reputation and daily routine. */
final class SpeciesVillagers {

    private SpeciesVillagers() {
    }

    /** The profession of a villager or zombie villager, or null. */
    static Villager.@Nullable Profession profession(int id) {
        NamespacedKey k = NamespacedKey.fromString(text(id, "profession"));
        return k == null ? null : Registry.VILLAGER_PROFESSION.get(k);
    }

    /** The type of a villager or zombie villager, or null. */
    static Villager.@Nullable Type villagerType(int id) {
        NamespacedKey k = NamespacedKey.fromString(text(id, "villager_type"));
        return k == null ? null : Registry.VILLAGER_TYPE.get(k);
    }

    static void register() {
        villager();
        reputation();
        merchant();
        Class<?> w = WanderingTrader.class;
        integer(w, "getDespawnDelay", "setDespawnDelay", "despawn_delay", 0);
        place(w, "getWanderingTowards", "setWanderingTowards", "wander_target");
        // Paper switches that no save keeps.
        on(w, "canDrinkPotion", 0, (id, s, a) -> local(id, "drink_potion", true));
        on(w, "setCanDrinkPotion", 1, (id, s, a) -> putLocal(id, "drink_potion", a[0]));
        on(w, "canDrinkMilk", 0, (id, s, a) -> local(id, "drink_milk", true));
        on(w, "setCanDrinkMilk", 1, (id, s, a) -> putLocal(id, "drink_milk", a[0]));
    }

    private static void villager() {
        Class<?> v = Villager.class;
        on(v, "getProfession", 0, (id, s, a) -> profession(id));
        on(v, "setProfession", 1, (id, s, a) -> put(id, "profession", MobState.key(Objects.requireNonNull(a[0]))));
        on(v, "getVillagerType", 0, (id, s, a) -> villagerType(id));
        on(v, "setVillagerType", 1, (id, s, a) -> put(id, "villager_type", MobState.key(Objects.requireNonNull(a[0]))));
        on(v, "getVillagerLevel", 0, (id, s, a) -> num(id, "villager_level", 1));
        on(v, "setVillagerLevel", 1, (id, s, a) -> {
            int level = (Integer) a[0];
            if (level < 1 || level > 5) {
                throw new IllegalArgumentException("level must be between [1, 5]");
            }
            return put(id, "villager_level", level);
        });
        on(v, "getVillagerExperience", 0, (id, s, a) -> num(id, "villager_xp", 0));
        on(v, "setVillagerExperience", 1, (id, s, a) -> {
            if ((Integer) a[0] < 0) {
                throw new IllegalArgumentException("Experience (" + a[0] + ") must be positive");
            }
            return put(id, "villager_xp", a[0]);
        });
        integer(v, "getRestocksToday", "setRestocksToday", "restocks_today", 0);
        on(v, "increaseLevel", 1, (id, s, a) -> {
            int amount = (Integer) a[0];
            if (amount <= 0) {
                throw new IllegalArgumentException("Level earned must be positive");
            }
            long target = num(id, "villager_level", 1) + amount;
            if (target < 1 || target > 5) {
                throw new IllegalArgumentException("Final level reached after the donation (" + target
                        + ") must be between [1, 5]");
            }
            return MobState.act(id, "increase_level", amount) instanceof Long l && l != 0;
        });
        on(v, "addTrades", 1, (id, s, a) -> {
            if ((Integer) a[0] <= 0) {
                throw new IllegalArgumentException("Number of trades unlocked must be positive");
            }
            return MobState.act(id, "add_trades", a[0]) instanceof Long l && l != 0;
        });
        on(v, "restock", 0, (id, s, a) -> MobState.act(id, "restock", null));
        on(v, "updateDemand", 0, (id, s, a) -> MobState.act(id, "update_demand", null));
        on(v, "shakeHead", 0, (id, s, a) -> MobState.act(id, "shake_head", null));
        on(v, "wakeup", 0, (id, s, a) -> MobState.act(id, "wakeup", null));
        on(v, "sleep", 1, (id, s, a) -> {
            Location at = Objects.requireNonNull((Location) a[0], "Location cannot be null");
            if (at.getWorld() == null) {
                throw new IllegalArgumentException("Location needs to be in a world");
            }
            if (!at.getWorld().equals(((Entity) s).getWorld())) {
                throw new IllegalArgumentException("Cannot sleep across worlds");
            }
            return MobState.act(id, "sleep", MobState.blockText(at)) instanceof Long l && l != 0;
        });
        on(v, "zombify", 0, (id, s, a) -> MobState.act(id, "zombify", null) instanceof Long made
                && MobState.entity(made) instanceof ZombieVillager z ? z : null);
        on(AbstractVillager.class, "resetOffers", 0, (id, s, a) -> MobState.act(id, "reset_offers", null));
    }

    // Gossip records as uuid,kind,value by player, like the vanilla gossip container.
    private static Map<UUID, Reputation> reputations(int id) {
        Map<UUID, Reputation> out = new LinkedHashMap<>();
        for (String rec : text(id, "gossips").split(";")) {
            String[] p = rec.split(",");
            if (p.length != 3) {
                continue;
            }
            ReputationType type = ReputationType.valueOf(p[1].toUpperCase(Locale.ROOT));
            out.computeIfAbsent(UUID.fromString(p[0]), u -> new Reputation())
                    .setReputation(type, Integer.parseInt(p[2]));
        }
        return out;
    }

    private static @Nullable Object setReputations(int id, Map<UUID, Reputation> all) {
        StringBuilder b = new StringBuilder();
        for (Map.Entry<UUID, Reputation> e : all.entrySet()) {
            for (ReputationType type : ReputationType.values()) {
                int value = e.getValue().getReputation(type);
                if (value != 0) {
                    b.append(b.isEmpty() ? "" : ";").append(e.getKey()).append(',')
                            .append(type.name().toLowerCase(Locale.ROOT)).append(',').append(value);
                }
            }
        }
        return put(id, "gossips", b.toString());
    }

    private static void reputation() {
        Class<?> v = Villager.class;
        on(v, "getReputation", 1, (id, s, a) -> {
            Reputation r = reputations(id).get(Objects.requireNonNull((UUID) a[0], "uniqueId"));
            return r == null ? new Reputation() : r;
        });
        on(v, "getReputations", 0, (id, s, a) -> Collections.unmodifiableMap(reputations(id)));
        on(v, "setReputation", 2, (id, s, a) -> {
            Map<UUID, Reputation> all = reputations(id);
            Reputation r = Objects.requireNonNull((Reputation) a[1], "reputation");
            Map<ReputationType, Integer> copy = new EnumMap<>(ReputationType.class);
            for (ReputationType type : ReputationType.values()) {
                copy.put(type, r.getReputation(type));
            }
            all.put(Objects.requireNonNull((UUID) a[0], "uniqueId"), new Reputation(copy));
            return setReputations(id, all);
        });
        on(v, "setReputations", 1, (id, s, a) -> {
            Map<UUID, Reputation> all = reputations(id);
            @SuppressWarnings("unchecked")
            Map<UUID, Reputation> more = (Map<UUID, Reputation>) a[0];
            all.putAll(new HashMap<>(more));
            return setReputations(id, all);
        });
        on(v, "clearReputations", 0, (id, s, a) -> put(id, "gossips", ""));
    }

    /** Reads the offers of a merchant through host call 126. */
    static List<MerchantRecipe> offers(int id) {
        List<MerchantRecipe> out = new ArrayList<>();
        HostCall.Result r = HostCall.call(HostCall.MOB_OFFERS, 0, new Wire.Writer().i32(id).i32(0).toBytes());
        if (!r.ok()) {
            return out;
        }
        Wire.Reader in = r.reader();
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            ItemStack result = item(in.bytes());
            int count = in.i32();
            List<ItemStack> ingredients = new ArrayList<>();
            for (int j = 0; j < count; j++) {
                ingredients.add(item(in.bytes()));
            }
            int uses = in.i32();
            int maxUses = in.i32();
            boolean reward = in.i32() != 0;
            int xp = in.i32();
            float multiplier = (float) Double.longBitsToDouble(in.i64());
            int demand = in.i32();
            int special = in.i32();
            MerchantRecipe recipe = new MerchantRecipe(result, uses, maxUses, reward, xp, multiplier, demand, special);
            recipe.setIngredients(ingredients);
            out.add(recipe);
        }
        return out;
    }

    private static ItemStack item(byte[] bytes) {
        ItemStack s = ItemCodec.decode(bytes);
        return s == null ? ItemStack.empty() : s;
    }

    /** Replaces the offers of a merchant through host call 126. */
    static @Nullable Object setOffers(int id, List<MerchantRecipe> recipes) {
        Wire.Writer w = new Wire.Writer().i32(id).i32(1).i32(recipes.size());
        for (MerchantRecipe r : recipes) {
            Objects.requireNonNull(r, "recipe");
            w.bytes(ItemCodec.encode(r.getResult()));
            List<ItemStack> ingredients = r.getIngredients();
            w.i32(ingredients.size());
            for (ItemStack s : ingredients) {
                w.bytes(ItemCodec.encode(s));
            }
            w.i32(r.getUses()).i32(r.getMaxUses()).i32(r.hasExperienceReward() ? 1 : 0)
                    .i32(r.getVillagerExperience()).i64(Double.doubleToLongBits(r.getPriceMultiplier()))
                    .i32(r.getDemand()).i32(r.getSpecialPrice());
        }
        HostCall.call(HostCall.MOB_OFFERS, 0, w.toBytes());
        return null;
    }

    private static void merchant() {
        Class<?> m = AbstractVillager.class;
        on(m, "getRecipes", 0, (id, s, a) -> Collections.unmodifiableList(offers(id)));
        @SuppressWarnings("unchecked")
        MobState.Call setter = (id, s, a) -> setOffers(id, new ArrayList<>((List<MerchantRecipe>) a[0]));
        on(m, "setRecipes", 1, setter);
        on(m, "getRecipe", 1, (id, s, a) -> offers(id).get((Integer) a[0]));
        on(m, "setRecipe", 2, (id, s, a) -> {
            List<MerchantRecipe> list = offers(id);
            list.set((Integer) a[0], Objects.requireNonNull((MerchantRecipe) a[1], "recipe"));
            return setOffers(id, list);
        });
        on(m, "getRecipeCount", 0, (id, s, a) -> offers(id).size());
        on(m, "isTrading", 0, (id, s, a) -> num(id, "trading_player", -1) >= 0);
        on(m, "getTrader", 0, (id, s, a) -> MobState.entity(num(id, "trading_player", -1)) instanceof HumanEntity h
                ? h : null);
    }
}

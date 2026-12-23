package dev.magnetite.bridge.plugin;

import dev.magnetite.bridge.registry.OldNames;
import java.util.Map;
import java.util.function.Predicate;
import org.jspecify.annotations.Nullable;

/** Points plugin classes from names the plugin API had in older versions to the current ones. */
final class OldApi {

    private record Member(String owner, String name, String type) {
    }

    private static final String HELPER = "dev/magnetite/bridge/plugin/OldConstants";
    private static final String MATERIAL = "org/bukkit/Material";
    private static final int INVOKE_VIRTUAL = 5;
    private static final int INVOKE_STATIC = 6;
    private static final int INVOKE_INTERFACE = 9;

    private static final Map<String, String> CLASSES = Map.of(
            "org/bukkit/util/Consumer", "java/util/function/Consumer",
            "org/bukkit/entity/TextDisplay$TextAligment", "org/bukkit/entity/TextDisplay$TextAlignment",
            "org/spigotmc/event/entity/EntityMountEvent", "org/bukkit/event/entity/EntityMountEvent",
            "org/spigotmc/event/entity/EntityDismountEvent", "org/bukkit/event/entity/EntityDismountEvent",
            "org/bukkit/block/data/type/Crafter$Orientation", "org/bukkit/block/Orientation",
            "org/bukkit/block/data/type/Jigsaw$Orientation", "org/bukkit/block/Orientation",
            "org/bukkit/block/data/type/PinkPetals", "org/bukkit/block/data/type/FlowerBed",
            "org/bukkit/block/data/type/PointedDripstone$Thickness",
            "org/bukkit/block/data/type/Speleothem$Thickness");

    private static final Map<Member, Member> METHODS = Map.ofEntries(
            helper("java/lang/Enum", "valueOf", "(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;", "any"),
            helper(MATERIAL, "values", "()[Lorg/bukkit/Material;", "materials"),
            find(MATERIAL, "valueOf", "material"),
            find(MATERIAL, "getMaterial", "getMaterial"),
            find(MATERIAL, "matchMaterial", "matchMaterial"),
            find("org/bukkit/entity/EntityType", "valueOf", "entityType"),
            find("org/bukkit/entity/EntityType", "fromName", "entityTypeFromName"),
            find("org/bukkit/Particle", "valueOf", "particle"),
            find("org/bukkit/potion/PotionType", "valueOf", "potionType"),
            find("org/bukkit/inventory/ItemFlag", "valueOf", "itemFlag"),
            find("org/bukkit/DyeColor", "valueOf", "dyeColor"),
            find("org/bukkit/loot/LootTables", "valueOf", "lootTable"),
            profile("org/bukkit/OfflinePlayer"), profile("org/bukkit/entity/Player"),
            retyped("org/bukkit/Bukkit", "getMap", "(S)Lorg/bukkit/map/MapView;", "(I)Lorg/bukkit/map/MapView;"),
            retyped("org/bukkit/Server", "getMap", "(S)Lorg/bukkit/map/MapView;", "(I)Lorg/bukkit/map/MapView;"),
            retyped("org/bukkit/map/MapView", "getId", "()S", "()I"),
            retyped("org/bukkit/event/entity/SlimeSplitEvent", "getEntity", "()Lorg/bukkit/entity/Slime;",
                    "()Lorg/bukkit/entity/AbstractCubeMob;"));

    private OldApi() {
    }

    /** Returns the current names of moved classes under their old names. */
    static Map<String, String> classes() {
        return CLASSES;
    }

    private static Map.Entry<Member, Member> helper(String owner, String name, String type, String now) {
        return Map.entry(new Member(owner, name, type), new Member(HELPER, now, type));
    }

    private static Map.Entry<Member, Member> find(String owner, String name, String now) {
        return helper(owner, name, "(Ljava/lang/String;)L" + owner + ";", now);
    }

    private static Map.Entry<Member, Member> retyped(String owner, String name, String type, String now) {
        return Map.entry(new Member(owner, name, type), new Member(owner, name, now));
    }

    private static Map.Entry<Member, Member> profile(String owner) {
        return retyped(owner, "getPlayerProfile", "()Lorg/bukkit/profile/PlayerProfile;",
                "()Lcom/destroystokyo/paper/profile/PlayerProfile;");
    }

    /** Returns a class of a plugin with the current names. */
    static byte[] update(byte[] bytes, Predicate<String> isInterface) {
        ClassNames names = new ClassNames(bytes);
        // Tables made for the numbered materials need all of them.
        boolean numbered = false;
        for (int i = 1; i < names.size() && !numbered; i++) {
            numbered = names.kind(i) == ClassNames.FIELD && names.owner(i).equals(MATERIAL)
                    && names.name(i).startsWith("LEGACY_");
        }
        for (int i = 1; i < names.size(); i++) {
            switch (names.kind(i)) {
                case ClassNames.UTF8 -> updateText(names, i);
                case ClassNames.FIELD -> updateField(names, i);
                case ClassNames.METHOD, ClassNames.INTERFACE_METHOD -> updateMethod(names, i, numbered);
                case ClassNames.HANDLE -> updateHandle(names, i, isInterface);
                default -> {
                    // Other constants name nothing of the plugin API.
                }
            }
        }
        return names.write();
    }

    private static void updateText(ClassNames names, int place) {
        String text = names.text(place);
        String now = currentTypes(text);
        if (!now.equals(text)) {
            names.setText(place, now);
        }
    }

    // A text is a class name or holds class names between L and one of two ends.
    private static String currentTypes(String text) {
        if (!text.contains("org/bukkit/") && !text.contains("org/spigotmc/")) {
            return text;
        }
        String whole = CLASSES.get(text);
        if (whole != null) {
            return whole;
        }
        String out = text;
        for (Map.Entry<String, String> type : CLASSES.entrySet()) {
            if (out.contains(type.getKey())) {
                out = out.replace("L" + type.getKey() + ";", "L" + type.getValue() + ";")
                        .replace("L" + type.getKey() + "<", "L" + type.getValue() + "<");
            }
        }
        return out;
    }

    private static void updateField(ClassNames names, int place) {
        String owner = names.owner(place);
        if (!owner.startsWith("org/bukkit/")) {
            return;
        }
        String name = names.name(place);
        String now = OldNames.constant(owner, name);
        if (!now.equals(name)) {
            names.setMember(place, ClassNames.FIELD, owner, now, names.type(place));
        }
    }

    private static void updateMethod(ClassNames names, int place, boolean numbered) {
        Member now = current(names, place, numbered);
        if (now != null) {
            int kind = now.owner.equals(HELPER) ? ClassNames.METHOD : names.kind(place);
            names.setMember(place, kind, now.owner, now.name, currentTypes(now.type));
        }
    }

    private static @Nullable Member current(ClassNames names, int place, boolean numbered) {
        String owner = names.owner(place);
        if (!owner.startsWith("org/bukkit/") && !owner.equals("java/lang/Enum")) {
            return null;
        }
        Member now = METHODS.get(new Member(owner, names.name(place), names.type(place)));
        return now != null && numbered && now.name.equals("materials") ? null : now;
    }

    // A method reference tells whether its class is an interface.
    private static void updateHandle(ClassNames names, int place, Predicate<String> isInterface) {
        int call = names.call(place);
        int member = names.member(place);
        if (names.kind(member) != ClassNames.METHOD || call != INVOKE_VIRTUAL && call != INVOKE_STATIC) {
            return;
        }
        String owner = names.owner(member);
        if (current(names, member, false) != null || !isInterface.test(owner)) {
            return;
        }
        names.setHandle(place, call == INVOKE_VIRTUAL ? INVOKE_INTERFACE : call, ClassNames.INTERFACE_METHOD,
                currentTypes(owner), names.name(member), currentTypes(names.type(member)));
    }
}

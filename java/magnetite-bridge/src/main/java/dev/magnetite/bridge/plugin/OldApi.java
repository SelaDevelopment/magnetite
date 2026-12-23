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
    private static final String NUMBERED_HELPER = "dev/magnetite/bridge/plugin/OldMaterials";
    private static final String MATERIAL = "org/bukkit/Material";
    private static final int INVOKE_VIRTUAL = 5;
    private static final int INVOKE_STATIC = 6;
    private static final int INVOKE_INTERFACE = 9;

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

    // What plugins without an api-version get instead.
    private static final Map<Member, Member> NUMBERED = Map.ofEntries(
            numbered("java/lang/Enum", "valueOf", "(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;", "any"),
            numbered(MATERIAL, "values", "()[Lorg/bukkit/Material;", "values"),
            numbered(MATERIAL, "valueOf", "(Ljava/lang/String;)Lorg/bukkit/Material;", "valueOf"),
            numbered(MATERIAL, "getMaterial", "(Ljava/lang/String;)Lorg/bukkit/Material;", "getMaterial"),
            numbered(MATERIAL, "getMaterial", "(I)Lorg/bukkit/Material;", "getMaterial"),
            numbered(MATERIAL, "matchMaterial", "(Ljava/lang/String;)Lorg/bukkit/Material;", "matchMaterial"));

    /** How a class uses the numbered materials of versions before 1.13. */
    enum Numbers {
        /** The class knows the current materials only. */
        NONE,
        /** The class names numbered materials next to the current ones. */
        SOME,
        /** Every material of the class is a numbered one. */
        ALL
    }

    private OldApi() {
    }

    private static Map.Entry<Member, Member> helper(String owner, String name, String type, String now) {
        return Map.entry(new Member(owner, name, type), new Member(HELPER, now, type));
    }

    private static Map.Entry<Member, Member> numbered(String owner, String name, String type, String now) {
        return Map.entry(new Member(owner, name, type), new Member(NUMBERED_HELPER, now, type));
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

    /** Tells how a class of a plugin uses the numbered materials. */
    static Numbers numbers(ClassNames names, PluginAge age) {
        boolean numbered = false;
        boolean newer = false;
        for (int i = 1; i < names.size(); i++) {
            if (names.kind(i) == ClassNames.FIELD && names.owner(i).equals(MATERIAL)
                    && names.type(i).equals("Lorg/bukkit/Material;")) {
                String name = names.name(i);
                numbered |= name.equals(OldMaterials.numbered(name));
                newer |= OldMaterials.getMaterial(name) == null;
            }
        }
        // A name newer than the numbers shows that the class knows the current materials.
        return numbered ? Numbers.SOME : age.numbered() && !newer ? Numbers.ALL : Numbers.NONE;
    }

    /** Returns a class of a plugin with the current names. */
    static byte[] update(ClassNames names, Predicate<String> isInterface, Numbers numbers, PluginAge age) {
        for (int i = 1; i < names.size(); i++) {
            switch (names.kind(i)) {
                case ClassNames.UTF8 -> updateText(names, i, age.classes());
                case ClassNames.FIELD -> updateField(names, i, numbers, age);
                case ClassNames.METHOD, ClassNames.INTERFACE_METHOD -> updateMethod(names, i, numbers, age.classes());
                case ClassNames.HANDLE -> updateHandle(names, i, isInterface, numbers, age.classes());
                default -> {
                    // Other constants name nothing of the plugin API.
                }
            }
        }
        return names.write();
    }

    private static void updateText(ClassNames names, int place, Map<String, String> classes) {
        String text = names.text(place);
        String now = currentTypes(text, classes);
        if (!now.equals(text)) {
            names.setText(place, now);
        }
    }

    // A text is a class name or holds class names between L and one of two ends.
    private static String currentTypes(String text, Map<String, String> classes) {
        if (!text.contains("org/bukkit/") && !text.contains("org/spigotmc/")) {
            return text;
        }
        String whole = classes.get(text);
        if (whole != null) {
            return whole;
        }
        String out = text;
        for (Map.Entry<String, String> type : classes.entrySet()) {
            if (out.contains(type.getKey())) {
                out = out.replace("L" + type.getKey() + ";", "L" + type.getValue() + ";")
                        .replace("L" + type.getKey() + "<", "L" + type.getValue() + "<");
            }
        }
        return out;
    }

    private static void updateField(ClassNames names, int place, Numbers numbers, PluginAge age) {
        String owner = names.owner(place);
        if (!owner.startsWith("org/bukkit/")) {
            return;
        }
        String name = names.name(place);
        String now = numbers == Numbers.ALL && owner.equals(MATERIAL)
                ? OldMaterials.numbered(name)
                : OldNames.constant(owner, name);
        // This name moved from one slanted banner pattern to another.
        if (age.mirrored() && owner.equals("org/bukkit/block/banner/PatternType") && name.equals("DIAGONAL_RIGHT")) {
            now = "DIAGONAL_UP_RIGHT";
        }
        if (!now.equals(name)) {
            names.setMember(place, ClassNames.FIELD, owner, now, names.type(place));
        }
    }

    private static void updateMethod(ClassNames names, int place, Numbers numbers,
            Map<String, String> classes) {
        Member now = current(names, place, numbers);
        if (now != null) {
            boolean helper = now.owner.equals(HELPER) || now.owner.equals(NUMBERED_HELPER);
            int kind = helper ? ClassNames.METHOD : names.kind(place);
            names.setMember(place, kind, now.owner, now.name, currentTypes(now.type, classes));
        }
    }

    private static @Nullable Member current(ClassNames names, int place, Numbers numbers) {
        String owner = names.owner(place);
        if (!owner.startsWith("org/bukkit/") && !owner.equals("java/lang/Enum")) {
            return null;
        }
        Member old = new Member(owner, names.name(place), names.type(place));
        Member numbered = numbers == Numbers.ALL ? NUMBERED.get(old) : null;
        if (numbered != null) {
            return numbered;
        }
        Member now = METHODS.get(old);
        // Tables made for the numbered materials need all of them.
        return now != null && numbers == Numbers.SOME && now.name.equals("materials") ? null : now;
    }

    // A method reference tells whether its class is an interface.
    private static void updateHandle(ClassNames names, int place, Predicate<String> isInterface, Numbers numbers,
            Map<String, String> classes) {
        int call = names.call(place);
        int member = names.member(place);
        if (names.kind(member) != ClassNames.METHOD || call != INVOKE_VIRTUAL && call != INVOKE_STATIC) {
            return;
        }
        String owner = names.owner(member);
        if (current(names, member, numbers) != null || !isInterface.test(owner)) {
            return;
        }
        names.setHandle(place, call == INVOKE_VIRTUAL ? INVOKE_INTERFACE : call, ClassNames.INTERFACE_METHOD,
                currentTypes(owner, classes), names.name(member), currentTypes(names.type(member), classes));
    }
}

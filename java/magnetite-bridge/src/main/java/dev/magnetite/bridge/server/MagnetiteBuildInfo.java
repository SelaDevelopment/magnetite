package dev.magnetite.bridge.server;

import io.papermc.paper.ServerBuildInfo;
import java.time.Instant;
import java.util.Optional;
import java.util.OptionalInt;
import net.kyori.adventure.key.Key;

/** Build information service read by Bukkit and Paper version messages. */
public final class MagnetiteBuildInfo implements ServerBuildInfo {

    /** The Minecraft version Magnetite implements. */
    public static final String MINECRAFT_VERSION = MinecraftVersion.NAME;

    /** The Bukkit API version string plugins parse. */
    public static final String BUKKIT_VERSION = MINECRAFT_VERSION + "-R0.1-SNAPSHOT";

    /** The brand name. */
    public static final String BRAND = "Magnetite";

    private static final Key BRAND_ID = Key.key("magnetite", "magnetite");

    /** Creates the service. Called by the service loader. */
    public MagnetiteBuildInfo() {
    }

    /** Returns the bridge version from the jar manifest. */
    public static String bridgeVersion() {
        String version = MagnetiteBuildInfo.class.getPackage().getImplementationVersion();
        return version != null ? version : "dev";
    }

    // The part of the version after the Minecraft release.
    static String serverVersion(int build) {
        return build > 0 ? "build." + build : bridgeVersion();
    }

    @Override
    public Key brandId() {
        return BRAND_ID;
    }

    @Override
    public boolean isBrandCompatible(Key brandId) {
        return brandId.equals(BRAND_ID) || brandId.equals(BRAND_PAPER_ID);
    }

    @Override
    public String brandName() {
        return BRAND;
    }

    @Override
    public String minecraftVersionId() {
        return MINECRAFT_VERSION;
    }

    @Override
    public String minecraftVersionName() {
        return MINECRAFT_VERSION;
    }

    @Override
    public OptionalInt buildNumber() {
        return MinecraftVersion.BUILD > 0 ? OptionalInt.of(MinecraftVersion.BUILD) : OptionalInt.empty();
    }

    @Override
    public Instant buildTime() {
        return Instant.EPOCH;
    }

    @Override
    public Optional<String> gitBranch() {
        return Optional.empty();
    }

    @Override
    public Optional<String> gitCommit() {
        return Optional.empty();
    }

    @Override
    public String asString(StringRepresentation representation) {
        String simple = MINECRAFT_VERSION + "-" + serverVersion(MinecraftVersion.BUILD);
        return switch (representation) {
            case VERSION_SIMPLE -> simple;
            case VERSION_FULL -> simple + " (MC: " + MINECRAFT_VERSION + ")";
        };
    }
}

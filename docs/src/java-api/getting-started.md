# Getting started with the Java API

> **Partly available.** The entry point, the [packet service](packets.md), the [map service](maps.md), the [snapshot service](snapshots.md), [block batches](block-batch.md) and the [metrics service](metrics.md) work. The tile and threading services are planned and throw UnsupportedOperationException.

This page adds the Magnetite Java API to a Paper plugin and calls it for the first time.

## Add the dependency

The API is on a public Maven repository and needs no login. Depend on it as compile-only. It brings paper-api with it.

```kotlin
repositories {
    maven("https://magnetite.rishon.systems/maven")
    maven("https://repo.papermc.io/repository/maven-public/")
}

dependencies {
    compileOnly("dev.magnetite:magnetite-api:0.1.0-SNAPSHOT")
}

java {
    toolchain.languageVersion.set(JavaLanguageVersion.of(25))
}
```

- Never shade magnetite-api. The server provides it, and a shaded copy breaks the service lookup.
- Java 25 is required, matching the embedded JVM.
- The repository holds the API of the newest release. Gradle looks for a newer snapshot once a day, or at once with --refresh-dependencies.

To try your own changes to the API, install it into your local Maven repository and add mavenLocal() to your plugin:

```sh
cd java
gradle :magnetite-api:publishToMavenLocal
```

## Declare threading in plugin.yml

> **Planned.** Every plugin runs as LEGACY. A plugin with folia-supported loads, and magnetite.parallel-safe is not read yet.

Plugins are legacy by default and need no new keys. Opt in to parallel execution only when your code follows the rules in [Threading](threading.md).

```yaml
name: MyPlugin
main: com.example.MyPlugin
version: 1.0.0

# Either key makes the plugin run on worker threads.
folia-supported: true
magnetite:
  parallel-safe: true
```

| Keys present | Mode | Where listeners and region tasks run |
|---|---|---|
| none | LEGACY | Server thread, by lease lending |
| folia-supported | REGION_THREADED | Tile workers, region scheduler rules |
| magnetite.parallel-safe | PARALLEL_SAFE | Tile workers |

The same keys work in paper-plugin.yml.

## Use the API

```java
public final class MyPlugin extends JavaPlugin {
    @Override
    public void onEnable() {
        Magnetite.find().ifPresentOrElse(
                server -> getLogger().info("Magnetite " + server.version()
                        + ", protocol " + server.protocolVersion()),
                () -> getLogger().info("Not running on Magnetite"));
    }
}
```

## Support Paper too

On Paper the dev.magnetite.api classes do not exist. Keep every Magnetite reference in its own class and only load it after a class check.

```java
public final class MyPlugin extends JavaPlugin {
    @Override
    public void onEnable() {
        if (classExists("dev.magnetite.api.Magnetite")) {
            MagnetiteHooks.enable(this);
        }
    }

    private static boolean classExists(String name) {
        try {
            Class.forName(name);
            return true;
        } catch (ClassNotFoundException e) {
            return false;
        }
    }
}

final class MagnetiteHooks {
    static void enable(JavaPlugin plugin) {
        MagnetiteServer server = Magnetite.server();
        plugin.getLogger().info("Magnetite extras on, tick " + server.currentTick());
    }
}
```

## Javadoc

Build it locally:

```sh
cd java
gradle :magnetite-api:javadoc
```

Output goes to java/magnetite-api/build/docs/javadoc. It links to the Paper 26.4.1 Javadoc for Bukkit types.

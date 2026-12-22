# Getting started with the Java API

> **Not available yet.** magnetite-api holds only the interfaces. The server does not provide them, so on Magnetite too Magnetite.find() is empty and Magnetite.server() throws IllegalStateException. This page describes the plan. Java plugins use the Paper API today.

This page adds the Magnetite Java API to a Paper plugin and calls it for the first time.

## Add the dependency

Until Magnetite publishes to a public repository, install the API into your local Maven repository:

```sh
cd java
gradle :magnetite-api:publishToMavenLocal
```

Then depend on it as compile-only. It brings paper-api with it.

```kotlin
repositories {
    mavenLocal()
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

## Declare threading in plugin.yml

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
                        + ", protocol " + server.protocolVersion()
                        + ", tile size " + server.tiles().tileSize()),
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
        plugin.getLogger().info("Magnetite extras on, mode " + server.threading().mode(plugin));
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

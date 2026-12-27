# Getting started

This page shows how to set up a Magnetite server on Windows or Linux, change its settings, add plugins and put it behind a proxy.

## Download

Each supported Minecraft version has a branch such as ver/26.4.1, and every push to it publishes the next numbered build of that version once all checks pass. The [download page](/download/) lists every build of every version and offers the newest 10 of each. Download the zip for your platform:

| Platform | File | Start |
|---|---|---|
| Windows x86_64 | magnetite-26.4.1-build.N-windows-x86_64.zip | start.bat |
| Linux x86_64 | magnetite-26.4.1-build.N-linux-x86_64.zip | bash start.sh |

1. Unzip it into an empty folder. It holds only the binary (magnetite.exe or magnetite) and the start script.
2. Run the start script. Like vanilla, the first start writes eula.txt and stops.
3. Set eula=true in it to agree to the [Minecraft EULA](https://aka.ms/MinecraftEULA), then start again. The server now creates plugins and adapters, and unpacks the plugin bridge into libraries.
4. In a 26.4.1 client, add localhost to the server list.
5. Type stop in the console to shut down.

The server takes `--port`, `--bind` and `--config <path>` on the command line. The first two override server.properties, and the last names the magnetite.toml to use, with server.properties next to it.

Plugins need JDK 25. Magnetite finds it through java_home, JAVA_HOME or java on the path. Hosting panels use the Linux build. See [Hosting panels](deploy/hosting-panels.md).

## Build from source

| Tool | Version | Used for |
|---|---|---|
| Rust | 1.95, pinned by rust-toolchain.toml | The server |
| JDK | 25 | Extractor, codec oracle, Java API, plugin host |
| Gradle | 9 | The java directory |
| Vanilla server jar | 26.4.1 | Extracted data. Stays on your machine. |

1. Extract vanilla data from your own jar. Output goes to the git ignored generated directory.

   ```sh
   cargo xtask extract --jar <path-to-26.4.1-jar>
   ```

2. Build the plugin bridge and a zip for your platform.

   ```sh
   cargo xtask java
   cargo xtask dist
   ```

3. Unzip the zip from the release folder into an empty server folder and start it as described above.

- The build stops with a message naming the missing generated file and telling you to run the extract step, or, when generated holds another Minecraft version than the workspace targets, to extract again. Run the extract step again after switching jars.
- `cargo xtask release` builds both zips. On Windows the Linux binary is built in WSL, which needs Rust 1.95 there. With cargo-zigbuild and zig in WSL it runs on glibc 2.28 and newer, otherwise it needs the glibc of the WSL distro or newer.
- On Linux pass a binary built on Windows with --windows. On Windows, --linux takes a prebuilt Linux binary instead of building one in WSL.
- Each release file must stay below 100 MB, and the task fails when one does not.
- Each binary carries the plugin bridge, compressed. A newer binary replaces the files of the older bundle in libraries and leaves other files alone.
- Release builds use mimalloc as the global allocator. A plain cargo build keeps the system allocator, which on Windows falls behind from about 700 players. Add `--features mimalloc` to test performance.

## server.properties

Vanilla settings, written with vanilla defaults on first start. Every key keeps its vanilla meaning.

| Key | Default |
|---|---|
| server-ip | empty, all addresses |
| server-port | 25565 |
| motd | A Minecraft Server |
| max-players | 20 |
| online-mode | true |
| level-name | world |
| level-seed | empty, random |
| level-type | minecraft:normal, or minecraft:flat, minecraft:amplified, minecraft:large_biomes or minecraft:debug_all_block_states |
| gamemode | survival |
| difficulty | easy |
| hardcore | false |
| view-distance | 12 |
| simulation-distance | 4 |
| spawn-protection | 16 |
| white-list | true, like vanilla |
| op-permission-level | 4 |
| player-idle-timeout | 0, off |
| network-compression-threshold | 256 |
| region-file-compression | deflate, or lz4 or none |
| rate-limit | 0, off |
| enforce-secure-profile | true |
| prevent-proxy-connections | false |
| enable-status | true |
| hide-online-players | false |
| status-contact-details | empty, none |
| enable-legacy-status | true |
| allowed-connection-ids | empty, every client |
| accepts-transfers | false |
| chat-spam-threshold-seconds | 10 |
| command-spam-threshold-seconds | 10 |
| enable-rcon | false |
| rcon.port | 25575 |
| enable-query | false |
| query.port | 25565 |
| management-server-enabled | false |

The other vanilla keys are read too, such as allow-flight, force-gamemode, enforce-whitelist, the resource pack keys and the management server host, port and secret.

- status-contact-details is shown to players in the server list, for example an email address or a link. Plugins can change it in the ping event.
- allowed-connection-ids is a comma separated list. When it is set, only clients whose address carries one of the ids, as in `play.example.com?_id=lobby`, can ping or join. Other connections are closed without a message, like vanilla.
- key-rotation-period-seconds is accepted but has no effect. Magnetite makes a new login key for every connection, which is what vanilla does when the period is 0.
- text-filtering-config is accepted but has no effect. Magnetite does not send chat to a filter service.

A 64 by 64 `server-icon.png` next to server.properties is shown in the server list.

## Remote access and logs

- RCON needs enable-rcon and an rcon.password. Plugin commands work over RCON, and their output comes back in the reply. RCON is not encrypted, so keep its port away from the internet. A client has 10 seconds and three tries to log in, a wrong password is answered after one second and is written to the log with the address. Four connections of one address and 64 in total can wait for their login.
- Query answers the vanilla GameSpy4 protocol on query.port.
- The management server speaks the vanilla JSON-RPC protocol over WebSocket. It has no TLS of its own yet and starts only with management-server-tls-enabled=false. Put a TLS proxy in front of it when other computers can reach it.
- Logs go to the console and to logs/latest.log. Older logs are kept gzipped by date, and crash reports go to crash-reports.
- The console shows the colors of plugin messages, with warnings in yellow and errors in red, in terminals and hosting panel consoles. Set NO_COLOR=1 to turn colors off, or FORCE_COLOR=1 to turn them on where they are not detected. logs/latest.log stays plain.

## magnetite.toml

Magnetite settings. At every start the server adds the settings a newer build brought to the file, with their default values. Your own values and comments stay, and the console names what was added.

```toml
workers = 0
worldgen_threads = 0
code_of_conduct = ""
plugins = true
plugins_dir = "plugins"
adapters_dir = "adapters"
native_plugins = true
java_home = ""
libraries_dir = "libraries"
jvm_args = ["-Xmx2G", "-XX:+UseG1GC"]
class_archive = true
update_check = true
auto_update = false

[commands]
ping = true

[worlds]
nether = true
end = true

[saving]
player_data = true
advancements = true
stats = true

[advancements]
disabled = []

[connections]
max_waiting = 1024
max_waiting_per_address = 32
# throttle_ms = 4000

[proxy]
mode = "none"
secret = ""
secret_file = ""
bungeeguard_tokens = []
haproxy = false
haproxy_trusted = ["127.0.0.1/8", "::1"]
```

| Key | Default | Meaning |
|---|---|---|
| workers | 0 | Lattice worker threads, 0 means one per core |
| worldgen_threads | 0 | Generation threads, 0 means half the cores |
| code_of_conduct | empty | Rules shown before joining, empty disables them |
| plugins | true | Run Bukkit and Paper plugins. Java starts only when there is a plugin or an adapter |
| plugins_dir | plugins | Plugin jars and native plugins |
| adapters_dir | adapters | Community adapter jars, loaded with the plugins. A relative path sits next to the plugins folder |
| native_plugins | true | Load Rust plugins from the plugins folder |
| java_home | empty | JDK 25 home, empty uses JAVA_HOME or java on the path |
| libraries_dir | libraries | Bridge jars |
| jvm_args | Xmx2G, G1 | JVM options, see [Java options](#java-options) |
| class_archive | true | Keep the Java classes ready so later starts are faster |
| update_check | true | Look for newer builds, see [Updates](#updates) |
| auto_update | false | Install newer builds of the same Minecraft version, see [Updates](#updates) |
| commands.ping | true | Offer /ping to every player |
| worlds.nether, worlds.end | true | The server has the Nether and the End. Portals to a world that is off do nothing |
| saving.player_data | true | Write the inventory, position, health and everything else in the player file, see [Saving players](#saving-players) |
| saving.advancements | true | Write the advancement progress of players |
| saving.stats | true | Write the statistics of players |
| advancements.disabled | empty | Advancements nobody can see or earn, see [Turning off advancements](#turning-off-advancements) |
| connections.max_waiting | 1024 | Most connections whose player has not joined yet, 0 for no limit |
| connections.max_waiting_per_address | 32 | The same for one address, 0 for no limit |
| connections.throttle_ms | not set | Milliseconds one address waits between two logins, 0 or less for no wait. When it is not set, `connection-throttle` of bukkit.yml counts, and 4000 without that file |
| proxy.mode | none | none, velocity or bungeecord |
| proxy.secret | empty | Velocity forwarding secret |
| proxy.secret_file | empty | File holding the secret, used when secret is empty |
| proxy.bungeeguard_tokens | empty | Accepted BungeeGuard tokens, empty accepts any BungeeCord |
| proxy.haproxy | false | Expect a PROXY protocol v1 or v2 header on every connection |
| proxy.haproxy_trusted | loopback | Addresses or CIDR ranges allowed to connect while haproxy is on |

### Java options

Java starts only when a plugin or an adapter is installed, or when commands.yml or permissions.yml has own entries. A server without them runs without Java and needs less than 100 MB of memory.

Magnetite adds a few options that save memory. An option in jvm_args replaces the one it touches.

| Option | What it does |
|---|---|
| UseCompactObjectHeaders | Makes every Java object a little smaller |
| MinHeapFreeRatio=15, MaxHeapFreeRatio=30 | Gives unused heap back to the system |
| G1PeriodicGCInterval=300000 | Cleans up an idle server every 5 minutes |
| TrimNativeHeapInterval=60000 | Gives unused native memory back to the system, on Linux |

### Faster starts

The first start with a new set of plugins is slower, because Magnetite prepares two things for the next ones in libraries/.magnetite-cache:

- The Minecraft classes it changed for the plugins.
- A class archive with the classes the server and its plugins loaded. A second JVM makes it with low priority about a minute after the start. It takes about 200 MB of disk and needs 1.5 GB of free memory while it is made. On machines with less than four processors it waits until nobody plays.

A changed plugin, Java version or JVM option makes new files and deletes the old ones. The folder can be deleted at any time. class_archive = false turns the archive off. It is also off while jvm_args holds a Java agent or an archive of your own.

### Turning off advancements

`advancements.disabled` takes the same names as advancements.disabled in spigot.yml. A change needs a restart.

```toml
[advancements]
disabled = ["story/mine_stone", "minecraft:nether/root"]
```

| Name | What it turns off |
|---|---|
| "story/mine_stone" | This advancement. The ones below it stay and move up |
| "story/root" | The whole tab, because it is the first one of its tab |
| "minecraft" | Everything of a namespace, such as minecraft or the one of a data pack |
| "*" | Every advancement |

- Recipes appear in the recipe book through hidden advancements, so "*" and "minecraft" also stop that. Crafting still works. To keep the recipe book, turn off only the five tabs with `["story/root", "nether/root", "end/root", "adventure/root", "husbandry/root"]`.
- What players earned before stays in their files and is back once the advancement is on again.
- Advancements a plugin loads while the server runs always work, so toasts of plugins still show.

### Saving players

The `[saving]` settings match disable-saving of players, advancements and stats in spigot.yml. They suit lobbies and minigames, where players start fresh or a plugin keeps their data.

- A player who joins again gets back the last file that was written. Delete the files in `players` of the world folder to start everyone fresh.
- Without a player file, plugins see every join as the first one.
- Without player data, a vehicle a player rides while leaving and ender pearls still in the air are lost.
- Changes to magnetite.toml count after a restart. The console names what is not saved at every start.

### Connection limits

The `[connections]` limits hold back floods of connections. Server list pings count as waiting connections too. Players who are in the world never count.

- An IPv6 address counts with its whole /64 network.
- Connections from the computer the server runs on have no wait between logins. A load test from there with more than 32 clients at once needs a higher `max_waiting_per_address`, or 0.
- With a `proxy.mode` the limits are off, because every connection comes from the proxy. Set limits on the proxy instead.
- With `haproxy` on, the address in the PROXY header counts and not the one of the proxy.
- A TCP proxy or tunnel without PROXY protocol gives all players the same address. Set `throttle_ms = 0` and raise `max_waiting_per_address` there.

## Updates

The server looks for newer builds after it started and every 6 hours. When it is behind, the console says by how many builds and where to download the newest one. The version command shows the same, and both also tell when Magnetite is out for a newer Minecraft version. Nothing is downloaded or installed unless auto_update is on.

With auto_update = true in magnetite.toml the server also downloads the newest build for its own Minecraft version, checks its SHA-256 checksum and puts it in the place of its own file. The new build runs after the next restart. The server never restarts on its own for it, never moves to another Minecraft version and leaves the start script and your settings alone.

- It needs the right to write to its folder. When it cannot install a build, the console says why and the old one stays.
- On Windows the old file stays as magnetite.exe.replaced until the next start.
- It looks for builds even when update_check is off.

The list of builds comes from GitHub's public API, and the request holds nothing about your server or its players. update_check = false in magnetite.toml turns it off, unless auto_update is on. Builds you compile yourself have no number and never look.

## Plugins

1. Put Bukkit or Paper plugin jars in plugins.
2. Put Rust plugins, the dll or so files, in plugins too. They must be built with the same Rust version as the server.
3. Put community adapter jars, which extend another plugin, in adapters. The server creates the folder.
4. With a plugin installed, the first start downloads Mojang's authlib from Mojang's library server into libraries, for plugins that use player profiles. The server starts without it if the download fails.
5. When a plugin uses Minecraft classes, the first start also downloads Mojang's server jar into libraries/minecraft. It is never shipped with Magnetite.
6. Plugins load before the Done line.

See the [compatibility page](plugins/compatibility.md) for how plugins are supported.

## Proxies

- Velocity: set `proxy.mode = "velocity"` and the forwarding secret. Magnetite asks for forwarding version 4.
- BungeeCord: set `proxy.mode = "bungeecord"` and enable ip forwarding on the proxy. BungeeGuard tokens are checked when listed.
- With a proxy mode on, Mojang login is skipped, so only let the proxy reach the server port.
- Keep `online-mode=true` behind Velocity to keep signed chat working.
- With `haproxy` on, connections from addresses outside `haproxy_trusted` are refused.

## Next

- [Moving from Paper or Folia](moving-from-paper.md)
- [Architecture overview](architecture/overview.md)
- [Compatibility](plugins/compatibility.md)

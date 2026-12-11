# Hosting panels

Magnetite runs on a game server panel or container host that starts a Paper server. Only the startup command changes.

## Setup

1. Create a server from the panel's Paper server template with the Java 25 image.
2. In the admin area, open the server, then Startup, and set the startup command to bash start.sh.
3. Download the Linux zip from the [download page](../download/index.html), upload it in the file manager and unarchive it in the server root.
4. Start the server. The first start stops at the Minecraft EULA. Accept it in the prompt the panel shows, which writes eula=true and restarts the server, or set eula=true in eula.txt yourself.

## What the stock template still does

| Part | Detail |
|---|---|
| Port | The template writes server-port into server.properties and Magnetite reads it |
| Ready | Magnetite prints the vanilla Done line the panel waits for |
| Stop | The stop button sends stop |
| Console | Magnetite sees P_SERVER_UUID and reads plain lines, like Paper with jline off, so commands show once |
| Java | The Java 25 image provides the JVM that runs plugins |

## Notes

- The panel runs the startup command without a shell, so chaining with && does not work. start.sh makes the binary executable itself.
- Plugin jars go in plugins.
- The release needs glibc 2.28 or newer, which the Java 25 image has.
- Only Linux x86_64 nodes are supported.
- The jar the template installs is unused and can be deleted.

## Building the release

```sh
cargo xtask java
cargo xtask dist
```

On a Linux host this writes release/magnetite-linux-x86_64.zip. Builds made by CI are on the [download page](../download/index.html). See [Build from source](../getting-started.md#build-from-source) for the other options.

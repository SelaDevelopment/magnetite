# Updating Minecraft

Every Minecraft release Magnetite supports has its own branch, named `ver/<version>` such as `ver/26.4.1`. Fixes for that release land there. The newest version branch is the repository's default branch. An update starts as a new version branch cut from the newest one, and it is pushed once the checklist below passes, because every push that passes CI publishes a build.

Pushing to a version branch runs CI. When every check passes, CI starts the release workflow, and when any check fails nothing is published. The release workflow checks that the branch name matches the version in the root `Cargo.toml`, builds Windows and Linux on GitHub's runners and publishes the next build of that version as a release tagged `<version>-build.<n>`, such as `26.4.1-build.4`. Its notes list the commits since the previous build. Each build has a Windows and a Linux zip, and each zip holds only the server binary and its start script. Pushes that only change docs, markdown, the site or files under `.github` publish no build, unless code from an earlier push that failed its checks is still unpublished. Each version keeps the releases of its newest 10 builds. The workflow in `.github/workflows/old-builds.yml` deletes older ones after every build and leaves their tags. The [download page](/download/) lists every build and takes the deleted ones from the tags.

## The version

The `[workspace.metadata.minecraft]` table in the root `Cargo.toml` names the release the branch speaks.

```toml
[workspace.metadata.minecraft]
version = "26.4.1"
protocol = 779
data-version = 5141
```

CI and the release workflow read the version from it to download the right server jar, and the bridge build turns it into the version constants Java plugins see. The `magnetite-data` build compares it with the extracted data and stops with a hint when they differ, so changing the table is the first step of an update.

## Checklist

1. Set the new version, protocol and data version in `[workspace.metadata.minecraft]`.
2. Run `cargo xtask extract --jar <path to the new server jar>`. The build works again once `generated` matches. Then run `cargo xtask fixtures` for the files the oracle tests compare with. Nothing from `generated` is ever committed.
3. Update the values that ship with the version.

   | File | Values |
   |---|---|
   | `crates/magnetite-api/src/lib.rs` | `MINECRAFT_VERSION`, `PROTOCOL_VERSION`, `DATA_VERSION`, and `API_REVISION` when plugin binaries are affected. A test compares them with the extracted data |
   | `crates/magnetite/src/vanilla.rs` | `VERSION` and the URL, SHA-1 and size of the server download from the version manifest. The same test checks `VERSION` |
   | `crates/magnetite/src/authlib.rs` | The authlib version, URL, SHA-1 and size the new version manifest lists |
   | `java/magnetite-bridge/build.gradle.kts` | The compile-only authlib version, the vanilla libraries the bridge compiles against, and commons-lang3 and commons-codec when Mojang raises them |
   | `crates/magnetite-data/src/lib.rs` | The protocol and data version its test expects |
   | `java/magnetite-bridge/src/test` | The data version `BridgeHarnessTest` expects |
   | `java/gradle.properties` | `paperApiVersion`, once Paper publishes an API for the new version |

4. Check the protocol. Packet ids come from the extracted `packets.json`, so a renumbering needs no code. Run `cargo xtask roundtrip`, which lets the vanilla codecs decode and re-encode every Rust packet sample. Every failure is a packet whose layout changed. Then run `cargo test -p magnetite-protocol`.
5. Check behaviour. Run the [same commands as CI](testing.md) with `MAGNETITE_REQUIRE_FIXTURES=1`, including the oracle suites for world generation, light, loot and random sequences. `cargo xtask decompile` writes the vanilla source to `reference/` for reading only. Port changes in your own words as [legal rules](legal.md) require.
6. Check storage. Worlds saved by the previous release must still load. Vanilla upgrades old chunks with DataFixerUpper, so compare a world saved by the old release after vanilla and Magnetite both opened it.
7. Update the version, protocol and data version in the docs: `README.md`, `CONTRIBUTING.md`, `site/index.html`, and every page under `docs/src` that a search for the old numbers finds.
8. Push the new version branch. CI runs, and once it passes the release workflow publishes its first build. Then make it the repository's default branch, so the docs site and new pull requests follow it.

## Fixes for an older release

Fix the bug on the oldest version branch that has it, then cherry-pick the commit onto the newer branches. Each push to a version branch publishes the next build of that release once its checks pass.

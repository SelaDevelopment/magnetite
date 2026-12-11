# Updating Minecraft

Every Minecraft release Magnetite supports has its own branch, named `ver/<version>` such as `ver/26.3`. Fixes for that release land there. Work on the next release happens on `master`, and its version branch is cut from `master` once the update is complete.

Pushing to a version branch runs CI and the release workflow. The workflow checks that the branch name matches the version in the root `Cargo.toml`, builds Windows and Linux on GitHub's runners and publishes the next build of that version as a release tagged `<version>-build.<n>`, such as `26.3-build.4`. Its notes list the commits since the previous build. Each build has a Windows and a Linux zip, and each zip holds only the server binary and its start script. Pushes that only change docs or markdown publish no build. The [download page](../download/index.html) lists every build.

## The version

The `[workspace.metadata.minecraft]` table in the root `Cargo.toml` names the release the branch speaks.

```toml
[workspace.metadata.minecraft]
version = "26.3"
protocol = 777
data-version = 5023
```

CI and the release workflow read the version from it to download the right server jar, and the bridge build turns it into the version constants Java plugins see. The `magnetite-data` build compares it with the extracted data and stops with a hint when they differ, so changing the table is the first step of an update.

## Checklist

1. Set the new version, protocol and data version in `[workspace.metadata.minecraft]`.
2. Run `cargo xtask extract --jar <path to the new server jar>`. The build works again once `generated` matches. Nothing from `generated` is ever committed.
3. Update the values that ship with the version.

   | File | Values |
   |---|---|
   | `crates/magnetite-api/src/lib.rs` | `MINECRAFT_VERSION`, `PROTOCOL_VERSION`, `DATA_VERSION`, and `API_REVISION` when plugin binaries are affected. A test compares them with the extracted data |
   | `crates/magnetite/src/vanilla.rs` | `VERSION` and the URL, SHA-1 and size of the server download from the version manifest. The same test checks `VERSION` |
   | `crates/magnetite/src/authlib.rs` | The authlib version, URL, SHA-1 and size the new version manifest lists |
   | `java/magnetite-bridge/build.gradle.kts` | The compile-only authlib version, the vanilla libraries the bridge compiles against, and commons-lang3 when Mojang raises it |
   | `java/gradle.properties` | `paperApiVersion`, once Paper publishes an API for the new version |

4. Check the protocol. Packet ids come from the extracted `packets.json`, so a renumbering needs no code. Run `cargo xtask roundtrip`, which lets the vanilla codecs decode and re-encode every Rust packet sample. Every failure is a packet whose layout changed. Then run `cargo test -p magnetite-protocol`.
5. Check behaviour. Run the same commands as CI, including the oracle suites for world generation, light, loot and random sequences. `cargo xtask decompile` writes the vanilla source to `reference/` for reading only. Port changes in your own words as [legal rules](legal.md) require.
6. Check storage. Worlds saved by the previous release must still load. Vanilla upgrades old chunks with DataFixerUpper, so compare a world saved by the old release after vanilla and Magnetite both opened it.
7. Update the version in the docs: `README.md`, `docs/src/introduction.md` and `docs/src/reference.md`.
8. Push `master` until CI passes, then create the version branch from it and push the branch. The release workflow publishes the zips.

## Fixes for an older release

Fix the bug on the oldest version branch that has it, then cherry-pick the commit onto newer branches and `master`. Each push to a version branch publishes the next build of that release, and earlier builds stay available.

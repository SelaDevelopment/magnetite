# Security Policy

## Supported versions

Magnetite is in active development. Security fixes land on the latest commit of `ver/26.4.1`, the default branch, and in the newest build.

## Reporting a vulnerability

Please do not open a public issue. Report it privately through [GitHub private vulnerability reporting](https://github.com/SelaDevelopment/magnetite/security/advisories/new).

Include the affected commit, the steps to reproduce and the impact. The advisory is published with credit once a fix is out, unless you prefer to stay anonymous.

## Scope

- **In scope:** the server, the network and protocol layer, proxy forwarding, the plugin bridge and the native plugin loader.
- **Out of scope:** bugs in third party plugins, and attacks that need operator access or a malicious plugin, since plugins run with full server rights.

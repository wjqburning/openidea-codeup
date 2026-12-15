# Developing the plugin

Use the [official v0.1.60 host and CLI](installation.md#1-build-the-host-and-cli).
Run these commands from this branch with its matching CLI on PATH.

```sh
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --target wasm32-wasip2 -- -D warnings
scripts/build.sh
node scripts/notices.mjs
node scripts/test-web.mjs ../openidea
```

The web tests use the OpenIDEA checkout's Playwright installation and system
Chrome. Adjust the last argument if your checkout is elsewhere. The tests
simulate API responses and exercise both editor tabs without sending writes.

[build.sh](../scripts/build.sh) copies the Wasm component into `plugin/dist/`
and the repository license into the package root alongside [NOTICE](../plugin/NOTICE).
It calls `openidea-plugin check` if available. Check for `ok` and link
the `plugin/` folder (`wjqburning.codeup`). Only the automated tests simulate
service responses.

After changing dependencies or bundled icons, review the upstream notices.
Run `node scripts/notices.mjs --write` and inspect the diff in `plugin/NOTICE`.
The check uses the locally cached Cargo sources for the locked Wasm target.
When testing a package, run `openidea-plugin pack plugin` after building and
check that the archive includes both `LICENSE` and `NOTICE` at its root.

## Where to make a change

- [Manifest](../plugin/plugin.toml) and [locales](../plugin/locales/) define commands, views, permissions and translations.
- [Rust code](../src/) handles Codeup requests, authentication, MR state and local Git operations. [Synthetic responses](../src/sample.rs) are compiled only for tests.
- [Web assets](../plugin/web/) implement the creation and detail tabs. The inbox and both tabs use the same SDK messaging bridge. Rust computes line ranges and validates review targets. The shared review pane renders the tree and visible lines.
- [Web interaction tests](../scripts/test-web.mjs) cover the browser side of the bridge. Verify native navigation in the official desktop build too.

## Manual checks

1. Link the plugin and open an MR in a dedicated test repository. Select a file in **Overview**. Verify that **Files** opens in the same MR tab with the chosen file selected.
2. Compare two source versions, view a single commit and return to the previous comparison. Inspect any failed required checks.
3. Open the creation tab, select two test branches, toggle WIP and preview a Markdown draft.
4. Verify that an unrelated project with no Codeup remote and no override shows an unlinked notice. Reserve conflict testing for a disposable clean checkout.

Record which steps used simulated responses. Keep live writes and merge operations
out of ordinary test runs. See the [remaining test plan](../TODO.md).

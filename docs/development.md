# Developing the plugin

Use the [matching upstream host and CLI](installation.md#1-build-the-host-and-cli).
Cargo fetches the pinned SDK independently. The web tests use the host checkout for Playwright.

Run these commands from the plugin checkout with the matching CLI on `PATH`.

```sh
cargo fmt --check
node scripts/notices.mjs
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --target wasm32-wasip2 -- -D warnings
scripts/build.sh --preview
scripts/build.sh
node scripts/test-web.mjs ../openidea
```

The web tests use the OpenIDEA checkout's Playwright installation and system
Chrome. Adjust the last argument if your checkout is elsewhere. The tests
simulate API responses and exercise the inbox and both editor tabs without sending writes.

| Build | Plugin ID | Folder to link |
| --- | --- | --- |
| Offline | `wjqburning.codeup-preview` | `target/preview/plugin/` |
| Connected | `wjqburning.codeup` | `plugin/` |

[build.sh](../scripts/build.sh) copies the Wasm component into the selected
folder and calls `openidea-plugin check` if available. Check for `ok` in the output.
The preview copies the web assets, locales and a reduced manifest. Edit the
source files under `plugin/` and rebuild the preview to pick up changes.

## Where to make a change

- [Manifest](../plugin/plugin.toml) and [locales](../plugin/locales/) define commands, views, permissions and translations.
- [Rust code](../src/) handles Codeup requests, authentication, MR state and local Git operations. [Sample data](../src/sample.rs) drives the offline build.
- [Web assets](../plugin/web/) implement the inbox, creation and detail tabs. The inline viewer shares the Rust comparison state with the native tool window.
- [Web interaction tests](../scripts/test-web.mjs) cover the browser side of the bridge. Verify native navigation in the upstream host too.

## Manual checks

1. Link the offline build and choose **All merge requests** → **Open** → **!41**. Select a file in **Overview**. Verify that **Files** opens in the same MR tab with the chosen file selected.
   Choose **Native review** and verify that the tool window shows the same files. Switch grouping, preview a file, open the Diff for `src/cart/price.ts`, verify the read-only thread on the second line of the right pane, locate the file and use Back to restore the filtered list.
   In **All comments**, select the same thread and choose **Go to comment line**. Verify the read-only Diff opens on line 2 on the right. Check that a general comment has no line action.
2. Compare two source versions, view a single commit and return to the previous comparison. Inspect the failing required check.
3. Open the creation tab, select two sample branches, toggle WIP and preview a Markdown draft.
4. For connected testing, use a dedicated Codeup repository. Verify that an unrelated project with no Codeup remote and no override shows an unlinked notice. Reserve conflict testing for a disposable clean checkout.

Record which steps used simulated responses. Keep live writes and merge operations
out of ordinary test runs. See the [remaining test plan](../TODO.md).

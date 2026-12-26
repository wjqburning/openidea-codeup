# Developing the plugin

Use the [matching upstream host and CLI](installation.md#1-build-the-host-and-cli).
Cargo fetches the pinned SDK independently. The web tests use the host checkout for Playwright.

Run these commands from the plugin checkout with the matching CLI on `PATH`.

```sh
cargo fmt --check
node scripts/notices.mjs
cargo test --locked
cargo test --locked --features local
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --target wasm32-wasip2 -- -D warnings
scripts/build.sh --preview
scripts/build.sh --local
scripts/build.sh
node scripts/test-web.mjs ../openidea
```

The web tests use the OpenIDEA checkout's Playwright installation and system
Chrome. Adjust the last argument if your checkout is elsewhere. The tests
simulate API responses and exercise the inbox and both editor tabs without sending writes.

| Build | Plugin ID | Folder to link |
| --- | --- | --- |
| Offline | `wjqburning.codeup-preview` | `target/preview/plugin/` |
| OpenIDEA Local | `wjqburning.codeup` | `target/local/plugin/` |
| Connected | `wjqburning.codeup` | `plugin/` |

[build.sh](../scripts/build.sh) copies the Wasm component into the selected
folder and calls `openidea-plugin check` if available. Check for `ok` in the output.
The preview copies the web assets, locales and a reduced manifest. Edit the
source files under `plugin/` and rebuild the preview to pick up changes.

When developing alongside the marketplace version, link only the Local build
in OpenIDEA Local. Deploy its manifest and Wasm together. The Local manifest omits marketplace screenshots so API 1.26 development hosts predating that metadata can parse it. A separate IDE
profile alone cannot isolate secrets on macOS. Local uses dedicated access
and refresh secret names and a separate session key. Existing marketplace
credentials stay in place. Sign in once in Local and verify that both
versions can renew independently. Never publish the Local artifact.

## Where to make a change

- [Manifest](../plugin/plugin.toml) and [locales](../plugin/locales/) define commands, views, permissions and translations.
- [Rust code](../src/) handles Codeup requests, authentication, MR state and local Git operations. [Sample data](../src/sample.rs) drives the offline build.
- [Review worktrees](../src/git/worktree.rs) share [Git operations](../src/git.rs) with conflict detection and resolution. The MR view supplies only the comparison revision. Exercise the action with a disposable Git fixture and confirm that cancellation, dirty checkouts and stale patch IDs never reset files or switch branches.
- [Editor discussion markers](../src/view/detail/inline.rs) use the existing discussion anchors and host decorations. The SHA-1 dependency computes Git blob IDs locally to compare the exact source text. It does not authenticate users or verify plugin packages.
- [Background reads](../src/view/inbox/background.rs) separate speculative results from visible lists and the review cache. [Async jobs](../src/reads.rs) measure active polling and HTTP suspension. The WebView records the next visible frame separately. Queued reads share one retry timer per window. Their 60-second deadline starts at submission, including time spent waiting for an HTTP slot.
- [Web assets](../plugin/web/) implement the inbox, creation and detail tabs. Each tab mounts a native review bound to its editor key and comparison revision. Discussions and line drafts share the same Rust snapshots.
- [Web interaction tests](../scripts/test-web.mjs) cover the browser side of the bridge. Verify native navigation in the upstream host too.

## Manual checks

1. Link the offline build and open **Tools → Codeup: Merge Requests → Codeup: All merge requests** → **Open** → **!41**. Select a file in **Overview**. Verify that **Files** opens in the same MR tab with the chosen file selected.
   Verify that the inbox stays visible alongside the native review. Switch grouping, preview a file, open the Diff for `src/cart/price.ts`, verify the read-only thread on the second line of the right pane, and locate the file in the tree.
   In **All comments**, select the same thread and choose **Go to comment line**. Verify the read-only Diff opens on line 2 on the right. Check that a general comment has no line action.
   Double-click a file in the embedded tree to open a separate Diff. Check that the Codeup tool window still shows the inbox and its filters.
2. Compare two source versions, view a single commit and return to the previous comparison. Inspect the failing required check.
3. Open the creation tab, search both branches, cancel a selection, then choose two sample branches. Open Files, change the source to match the target and verify the previous files disappear. Restore the source, inspect a single commit, return to Files and search for a reviewer. Toggle WIP and preview a Markdown draft.
4. For connected testing, use a dedicated Codeup repository. Verify that a project without a Codeup remote shows a notice with only **Refresh** in the toolbar, even when older versions saved a repository override. Confirm that refreshing after a Codeup remote becomes available restores the inbox. On a linked project, switch scopes from Tools, search for a target branch, cancel without changing the filter, then select a branch and clear it with **All**. Cancel a discussion load during progress, check that the next request stops and refresh to verify a complete result. Reserve conflict testing for a disposable clean checkout.

5. In a disposable linked repository, start a draft in the inbox. In Git's branches popup, open the actions for a published local branch and then its remote counterpart. Choose the Codeup creation action each time. Verify the source, title, default target, file comparison and reuse of the branch draft. Return to the original form and verify its edits. Check an unpublished branch and an unrelated remote. Neither should replace a draft or switch the checkout.

6. With a test MR tab open, replace a linked connected build in OpenIDEA Local
   with the Local build. On first use, sign in from the inbox. Check that the
   list and waiting MR reload without clicking Retry. Reload the same Local
   build and check that the session is reused. Use the isolated host tests
   for expiry, refresh rotation, access denial and revocation.

Record which steps used simulated responses. Keep live writes and merge operations
out of ordinary test runs. See the [remaining test plan](../TODO.md).

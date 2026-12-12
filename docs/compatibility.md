# Host compatibility and release status

**Development only.** The published host lacks APIs required by this plugin.
Both plugin variants use the same view declarations, including the offline sample.

| Component | Use |
| --- | --- |
| [wjqburning/openidea · `codex/codeup-integration`](https://github.com/wjqburning/openidea/tree/codex/codeup-integration) | Build the desktop host and `openidea-plugin` CLI from this fork. [`dbf7f65`](https://github.com/wjqburning/openidea/commit/dbf7f65af01669e3ce1b41c661293ed65dcb0207) is the reference snapshot for these instructions. |
| [OpenIDEA v0.1.59](https://github.com/l0ng-ai/openidea/releases/tag/v0.1.59) | Lacks the combined review and web tab extensions. No supported stock release has been established. |
| [Upstream PR #9620](https://github.com/l0ng-ai/openidea/pull/9620) | Provides the foundation for native change reviews. The plugin also needs changes outside this PR. |
| [Rust SDK at `fd3c3d0`](https://github.com/wjqburning/openidea/commit/fd3c3d03e13f4e8189fb5b2655c0f56efe9659dd) | Compile-time dependency pinned in [Cargo.toml](../Cargo.toml). Building the Wasm component with this SDK does not upgrade the running IDE. |

## What the fork adds

The [plugin manifest](../plugin/plugin.toml) declares `engines.openidea = "^1.23"`.
The API version alone cannot tell you whether a particular host understands these declarations.

| Surface | Host support used by Codeup |
| --- | --- |
| MR inbox | Native review views, `reviewScopes`, `tabTitle` and `reviewInEditor` group three scopes and open requests in editor tabs. |
| Status and filters | Grouped actions, anchored pickers, search, multi-selection and paging use the host's review toolbar and event handling. |
| Creation and detail tabs | `review = true` on web tabs and `openidea.tab.review` embed the native tree and Diff. The initial comparison key lets an overview click reveal a specific file. |
| Line comments | The native Diff forwards the selected line to the plugin. The plugin displays discussions separately. Full inline threads are tracked in [#3423](https://github.com/l0ng-ai/openidea/issues/3423). |

[WebView theme variables](https://github.com/l0ng-ai/openidea/issues/9844)
and the [Secrets settings layout fix](https://github.com/l0ng-ai/openidea/pull/9841)
concern appearance. Neither provides the missing review APIs.

## Before release

- Verify a published upstream desktop build and its matching CLI against both manifests and both editor tabs. Record the first supported version and pin a matching SDK.
- Exercise the [outstanding write scenarios](../TODO.md) on disposable requests, including rejected writes and stale revisions. Simulated responses alone cannot verify server behavior.
- Resolve the template redistribution question below before packaging.

## Third-party material

[description-templates.js](../plugin/web/description-templates.js) contains
five Chinese Markdown templates from the Codeup creation editor. See the
[Yunxiao template guide](https://help.aliyun.com/zh/yunxiao/user-guide/review-description-and-consolidation-template).
The project's [Apache-2.0 license](../LICENSE) covers its original code.
We have not confirmed redistribution rights for the template text. Verify
those terms or replace the text before release.

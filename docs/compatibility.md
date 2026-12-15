# Host compatibility and release status

**Development only.** The published host lacks APIs required by this plugin.
Both plugin variants use the same view declarations, including the offline sample.

| Component | Use |
| --- | --- |
| [wjqburning/openidea · `codex/codeup-integration`](https://github.com/wjqburning/openidea/tree/codex/codeup-integration) | Build the desktop host and `openidea-plugin` CLI from this fork. |
| [OpenIDEA v0.1.59](https://github.com/l0ng-ai/openidea/releases/tag/v0.1.59) | Lacks the combined review and web tab extensions. No supported stock release has been established. |
| [Upstream PR #9620](https://github.com/l0ng-ai/openidea/pull/9620) | Merged into upstream `main`. Provides the native read-only review tree and Diff for tool windows. |
| [Upstream Rust SDK](https://github.com/l0ng-ai/openidea/tree/9ad221ca833efb373cd1d42d81fc1a87c4479b7c/sdk/rust/openidea-plugin) | [Cargo.toml](../Cargo.toml) pins the merged 1.24 API. Rebuild both plugin variants and the integration host and CLI together when upgrading from the 1.23 prototype. |

## What the fork adds

The [plugin manifest](../plugin/plugin.toml) declares `engines.openidea = "^1.24"`.
The API version alone cannot tell you whether a particular host understands these declarations.

| Surface | Host support used by Codeup |
| --- | --- |
| MR inbox | `reviewScopes`, `tabTitle` and `reviewInEditor` group three scopes and open requests in editor tabs. |
| Status and filters | Grouped actions, anchored pickers, search, multi-selection and paging use the host's review toolbar and event handling. |
| Creation and detail tabs | `review = true` on web tabs and `openidea.tab.review` embed the native tree and Diff. The initial comparison key lets an overview click reveal a specific file. Tracked in [#10234](https://github.com/l0ng-ai/openidea/issues/10234). |
| Line comments | The native Diff forwards the selected line to the plugin. The plugin displays discussions separately. Full inline threads are tracked in [#3423](https://github.com/l0ng-ai/openidea/issues/3423). |

## Upstream UI support

The creation and detail tabs use OpenIDEA's [WebView theme variables](https://github.com/l0ng-ai/openidea/pull/9865)
for control colours, heights, corner radii and list density. Compact Mode changes
apply without reloading the form. The host renders [Secrets settings](https://github.com/l0ng-ai/openidea/pull/9841)
from the manifest. Both changes are upstream. The review extensions above still
require the integration build.

Browser session renewal requires the host implementation of
[form-encoded secret placeholders](https://github.com/l0ng-ai/openidea/pull/9676).
The pinned SDK's mock expands and form-encodes secrets before passing the
request to the test handler. It redacts echoed secrets in the response.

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

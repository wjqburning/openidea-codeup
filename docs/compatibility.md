# Host compatibility and release status

**Development preview.** Both packages use the [official 1.24 SDK](https://github.com/l0ng-ai/openidea/tree/9ad221ca833efb373cd1d42d81fc1a87c4479b7c/sdk/rust/openidea-plugin).
Use a matching [upstream build](installation.md). A compatible published desktop release has not been verified.

## Review surfaces

- [#9620](https://github.com/l0ng-ai/openidea/pull/9620) provides the native Codeup tool window. It hosts the inbox and the selected review, including file icons, grouping, expansion, preview, opening a read-only Diff and locating its source.
- Both web tabs use standard tab messages. The inline tree and Diff use the same revision, comparison keys and file contents as the tool window. The plugin computes line ranges with `gix-imara-diff` and handles line comments in the tab.
- The official interface does not embed a native view inside a web tab ([#10234](https://github.com/l0ng-ai/openidea/issues/10234)). The historical [integration branch](https://github.com/wjqburning/openidea/tree/codex/codeup-integration) demonstrated that layout. Neither build requires that fork.

## Upstream UI support

The creation and detail tabs use OpenIDEA's [WebView theme variables](https://github.com/l0ng-ai/openidea/pull/9865)
for control colours, heights, corner radii and list density. Compact Mode changes
apply without reloading the form. The host renders [Secrets settings](https://github.com/l0ng-ai/openidea/pull/9841)
from the manifest. Both changes are upstream.

Browser session renewal requires the host implementation of
[form-encoded secret placeholders](https://github.com/l0ng-ai/openidea/pull/9676).
The pinned SDK's mock expands and form-encodes secrets before passing the
request to the test handler. It redacts echoed secrets in the response.

## Before release

- Verify a published upstream desktop build and its matching CLI against both manifests and both editor tabs. Record the first supported version and pin a matching SDK.
- Exercise the [outstanding write scenarios](../TODO.md) on disposable requests, including rejected writes and stale revisions. Simulated responses alone cannot verify server behavior.
- Resolve the template redistribution question below before packaging.

## Third-party material

The inline viewer uses selected OpenIDEA and JetBrains expUI icons. See [NOTICE](../plugin/NOTICE) and [icon credits](../plugin/web/expui.js).

[description-templates.js](../plugin/web/description-templates.js) contains
five Chinese Markdown templates from the Codeup creation editor. See the
[Yunxiao template guide](https://help.aliyun.com/zh/yunxiao/user-guide/review-description-and-consolidation-template).
The project's [Apache-2.0 license](../LICENSE) covers its original code.
We have not confirmed redistribution rights for the template text. Verify
those terms or replace the text before release.

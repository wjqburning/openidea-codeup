# Host compatibility and release status

**0.3.0 development preview.** Both packages use the [official API 1.24 SDK](https://github.com/l0ng-ai/openidea/tree/e463c388ca6a6eed6570ead0de3844c19f73cb4c/sdk/rust/openidea-plugin).
Use the [matching upstream build](installation.md). A compatible published desktop release has not been verified.

## Review surfaces

- [#9620](https://github.com/l0ng-ai/openidea/pull/9620) provides the native review panel. It shares the Codeup tool window with the web inbox. Select **Native review** in either editor tab for file icons, grouping, expansion, preview, opening a Diff and locating its source.
- [#10618](https://github.com/l0ng-ai/openidea/pull/10618) adds native Diff discussions. Only the latest target-to-source comparison of an open, connected MR offers publishing. The offline sample shows existing discussions without write controls.
- [#10773](https://github.com/l0ng-ai/openidea/pull/10773) lets **Go to comment line** open a read-only Diff at the original side and line. The review Diff uses a separate API with no initial line argument.
- Both web tabs use standard tab messages. The inline tree and Diff use the same revision, comparison keys and file contents as the tool window. The plugin computes line ranges with `gix-imara-diff` and handles line comments in the tab.
- The official interface does not embed a native view inside a web tab ([#10234](https://github.com/l0ng-ai/openidea/issues/10234)). The historical [integration branch](https://github.com/wjqburning/openidea/tree/codex/codeup-integration) demonstrated that layout. Neither build requires that fork.

## Upstream UI support

The creation and detail tabs use OpenIDEA's [WebView theme variables](https://github.com/l0ng-ai/openidea/pull/9865)
for control colours, heights, corner radii and list density. Compact Mode changes
apply without reloading the form. The host renders [Secrets settings](https://github.com/l0ng-ai/openidea/pull/9841)
from the manifest. Both changes are upstream.

Browser session renewal requires the host implementation of
[form-encoded secret placeholders](https://github.com/l0ng-ai/openidea/pull/9676).
The SDK's mock expands and form-encodes secrets before passing the
request to the test handler. It redacts echoed secrets in the response.

## Before release

- Verify a published upstream desktop build and its matching CLI against both manifests and both editor tabs. Record the first supported version and pin a matching SDK.
- Exercise the [outstanding write scenarios](../TODO.md) on disposable requests, including rejected writes and stale revisions. Simulated responses alone cannot verify server behavior.

## Installation and testing limitations

- Review optional permissions on every install or upgrade. The host also preselected `editor.read` during an earlier upgrade from 0.1.41.
- After a reinstall or upgrade, a restored detail tab may ask you to reopen the MR from the inbox.
- HTTP 403 responses have automated coverage. A write with a restricted Codeup account and linking a disposable Projex work item still need live tests.
- Local conflict checks need Git credentials when commits are missing. Cloud sign-in alone does not authenticate a Git fetch.
- See the [remaining MR features](../TODO.md#remaining-gaps-in-the-mr-view) for label removal, work item discovery and activity history.

## Earlier verification on API 1.23

The signed [0.2.0 Beta](https://github.com/wjqburning/openidea-codeup/releases/tag/v0.2.0) targets [OpenIDEA v0.1.60](https://github.com/l0ng-ai/openidea/tree/v0.1.60).
The following results cover that host and earlier plugin builds only.

On macOS, OpenIDEA v0.1.60 installed the unsigned 0.1.40 package in a clean
profile. The system keychain still provided the existing account. A disposable
MR covered creation, editing, an inline comment and a reply. Version 0.1.41
also resolved a discussion with the original comment text.

On the same desktop build, 0.1.42 updated the inbox, detail heading and open
editor tab after a rename. The new title survived a refresh. Opening a file
from the overview selected its diff. The plugin closed the disposable MR and
Codeup confirmed the closed state. A second package differing only in plugin
ID started with empty secret entries, completed browser sign-in and refreshed
the inbox. Its local credentials and installation were removed after testing.

A second disposable MR covered assigning the author
as reviewer, attaching a label, requesting changes, publishing selected drafts
with approval and merging into a temporary target branch. A review opened
before a source update was rejected without posting the stale comment.
After the fixes included in 0.2.0, reopening a third MR restored its row
without a refresh. The merged MR showed two commits both before and after
opening the **Commits** tab. These checks used a development link on macOS.

On macOS, OpenIDEA v0.1.60 installed the signed 0.2.0 package from a local
catalog in a clean profile and upgraded a separate copy of 0.1.42. The fresh
install preselected `editor.read`. Clearing it left five required permissions.
The upgrade preserved those same five grants and the four declined options.
Both installations matched the signed files. The fresh install loaded three
sandbox requests after restoring the default catalog. The upgraded plugin
opened the changed files and displayed a diff. These checks used the existing
system keychain account and made no changes to the requests.

## Third-party material

[expui.js](../plugin/web/expui.js) bundles selected JetBrains expUI icons from
[OpenIDEA v0.1.60](https://github.com/l0ng-ai/openidea/tree/v0.1.60/src/ui/expui)
under [Apache-2.0](../LICENSE). The WebView uses the original paths with
theme-aware colors. Sidebar and editor tab icons resolve directly in the IDE.
The embedded trees show file-type icons for common extensions and a generic
document for other files. They cannot read the installed IDE file icon theme.

The package includes the project [LICENSE](../LICENSE) and [NOTICE](../plugin/NOTICE)
with credits for OpenIDEA and JetBrains and additional Rust dependency licenses.
The five [built-in Markdown templates](../plugin/web/description-templates.js)
are original to this plugin. Repository templates load from the selected
repository on demand and are not part of the package.

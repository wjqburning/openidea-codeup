# Host compatibility and release status

**Development preview.** This branch pins the official [v0.1.60 SDK](https://github.com/l0ng-ai/openidea/tree/v0.1.60/sdk/rust/openidea-plugin)
and targets API 1.23. The manifest was checked with the CLI built from that tag.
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

During the upgrade from 0.1.41, the host preselected `editor.read` even though
it was previously disabled. Clearing it before installation kept the plugin
on its five required permissions.

| Surface | Implementation |
| --- | --- |
| MR inbox | One web view with three scopes, filters and pagination. |
| Creation and detail | Two standard web tabs. Both use the same read-only tree and unified or split Diff. |
| Open in IDE Diff | The SDK opens the same file snapshots in a separate native editor. |
| Comments | The line number identifies the side and line. Rust validates the comparison and opens the SDK prompts. Discussions and replies are shown separately. |

The [native version](https://github.com/wjqburning/openidea-codeup/tree/main)
uses the [integration fork](https://github.com/wjqburning/openidea/tree/codex/codeup-integration).
This branch does not require its custom review exports or manifest fields.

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

- Retest optional permission defaults and revocation on a published host with the consent fixes.
- Exercise the [outstanding write scenarios](../TODO.md) on disposable requests, including rejected writes and stale revisions. Simulated responses alone cannot verify server behavior.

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

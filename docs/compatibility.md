# Host compatibility and release status

**0.3.0 development preview.** Both packages use the [official API 1.26 SDK](https://github.com/l0ng-ai/openidea/tree/e360b4ceabad4400f7d16cf338f425a2db0103f8/sdk/rust/openidea-plugin).
Use the [matching upstream build](installation.md). A compatible published desktop release has not been verified.

## Review surfaces

- [#11842](https://github.com/l0ng-ai/openidea/pull/11842) embeds the [native review tree](https://github.com/l0ng-ai/openidea/pull/9620) and read-only Diff in the creation and detail tabs. The inbox and filters remain available.
- [#10618](https://github.com/l0ng-ai/openidea/pull/10618) supports discussions in a separate Diff editor. Publishing requires a connected, open MR on its latest target and source versions. The offline sample shows existing threads read-only. The embedded Diff does not send gutter clicks. Its tree toolbar offers a line and side picker for the current preview.
- The in-tab line editor previews both available sides at the requested line. Choose a side before publishing or saving a draft.
- **Go to comment line** opens the original side and line in the IDE. The plugin keeps the discussion transcript and line drafts in the tab.
- The inbox target branch filter and both creation fields share an anchored dropdown that searches Codeup. Author and reviewer filters share selection and paging with the reviewer controls on both MR pages. **+** adds people in a popup anchored to the button. **Edit reviewers** preselects existing reviewers.
- [#11940](https://github.com/l0ng-ai/openidea/pull/11940) keeps discussion progress across calls. Activity and discussion navigation read one category per call and publish a complete result. Cancellation stops subsequent requests. Closing the tab, changing revisions or losing the continuation for 90 seconds releases the task. The host permits four detached tasks per plugin. Additional reads and inline Diff discussions use scoped tasks.

## Upstream UI support

- The connected build uses the [Git branch context menu](https://github.com/l0ng-ai/openidea/pull/7980) to open a draft with a verified Codeup source. It uses the existing Git read permission. The storage-only sample omits this menu.
- The [Tools submenu](https://github.com/l0ng-ai/openidea/pull/11169) exposes the creation and inbox actions. Find Action also lists each command.
- The connected package groups its [settings under Tools](https://github.com/l0ng-ai/openidea/pull/11968) and [focuses the repository field](https://github.com/l0ng-ai/openidea/pull/11898) from an unlinked inbox.
- [Call budgets](https://github.com/l0ng-ai/openidea/pull/10900) bound individual reads. Status totals run in a separate invocation after the list appears. Network calls remain synchronous within each invocation.

The creation and detail tabs use OpenIDEA's [WebView theme variables](https://github.com/l0ng-ai/openidea/pull/9865)
for control colours, heights, corner radii and list density. Compact Mode changes
apply without reloading the form. The host renders [Secrets settings](https://github.com/l0ng-ai/openidea/pull/9841)
from the manifest. Both changes are upstream.

Browser session renewal requires the host implementation of
[form-encoded secret placeholders](https://github.com/l0ng-ai/openidea/pull/9676).
The SDK's mock expands and form-encodes secrets before passing the
request to the test handler. It redacts echoed secrets in the response.

## Desktop verification on API 1.26

On macOS, the upstream build at `e360b4ce` ran the connected plugin with an
isolated ID and only the five required permissions. Browser sign-in and Git
remote discovery opened a private sandbox. An unpublished branch showed a
push prompt. Local and remote entries for a published branch preselected the
Codeup source. Reopening the draft preserved its Markdown. Canceling a remote
search kept the branch, and using the default branch as the source required
choosing a different target.

A disposable MR covered creation, viewing, posting one general comment and
closing. After fixing file navigation, the overview opened the selected file
in the embedded Diff. Switching to line discussions and back retained the
file. Commit review, sidebar navigation and a separate Diff editor displayed
the sample change. Codeup confirmed the closed status and the comment.
Both remote branch tips were unchanged. The test credentials and isolated
installation were removed.

A separate live run used the linked 0.3.0 build in OpenIDEA Local on macOS
with a private sandbox, two temporary branches and the author as reviewer.
Canceling and reopening the creation form restored both branches, Markdown,
reviewer and label. The inbox matched the created request by label. The
plugin edited the title, description and a general comment, published a line
comment and a reply, then resolved, reopened and resolved the thread again.
After a reply or a resolution in **All comments**, selection returned to
the first thread. Reselecting the original thread showed the correct change.
After the fix, a live retest in OpenIDEA Local on the merged sandbox request
kept the same line thread selected through reopening, posting a second reply
and resolving it again, even when the rows changed order. Automated tests
also cover navigation when the unresolved filter removes the selected thread.

A **Not pass** review published the selected line draft once. A source update
invalidated a pending approval and the changed file's read mark. The stale
approval was rejected without posting its message. Incremental review showed
only the changed file. Closing and reopening preserved a description edit
made while closed. The latest revision was approved and merged into the
temporary target. Git verified both parents, identical source and result
trees and an unchanged default branch. Codeup confirmed the merged state,
the approval, no unresolved threads and a further description edit after merge.

## Before release

- Verify a published upstream desktop build and its matching CLI against both manifests and both editor tabs. Record the first supported version and pin a matching SDK.
- Exercise the [outstanding write scenarios](../TODO.md) with a restricted test account and a dedicated Projex test item.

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
OpenIDEA renders the embedded review tree with its own file icons. The plugin
renders the overview tree and the discussion and draft panels.

The package includes the project [LICENSE](../LICENSE) and [NOTICE](../plugin/NOTICE)
with credits for OpenIDEA and JetBrains and additional Rust dependency licenses.
The five [built-in Markdown templates](../plugin/web/description-templates.js)
are original to this plugin. Repository templates load from the selected
repository on demand and are not part of the package.

# Host compatibility and release status

**0.7.0 Beta** requires OpenIDEA 0.1.64 or later with compatible plugin API 1.27 support.
The connected, Local and preview builds pin the [OpenIDEA 0.1.64 SDK](https://github.com/l0ng-ai/openidea/tree/99fed337097be4a73edf4b25b7280c8b8c3fc14c/sdk/rust/openidea-plugin).
On OpenIDEA 0.1.63, keep [0.6.0 Beta](https://github.com/wjqburning/openidea-codeup/releases/tag/v0.6.0) for API 1.26.

## Codeup 0.7.0 Beta

The [signed release](installation.md#install-the-signed-beta) contains the connected plugin. The offline sample is built separately from source.
The five required and six optional permissions are unchanged. Returning to the IDE checks visible reviews with `events`. Source file banners and markers also need `editor.read`.

The official OpenIDEA 0.1.64 macOS build installed the signed package from a local catalog. We checked both installation paths in a macOS VM and repeated them in isolated profiles on the host with read-only access to a sandbox repository. All installed 0.7.0 WebAssembly files matched the release build.

- **Clean install.** Codeup started with the five required permissions and all six optional permissions off. The inbox listed 16 requests. Opening a closed request showed two discussions and the native Diff for a changed file.
- **Upgrade from 0.6.0.** Updating in place preserved `events` and `editor.read` and kept the other four optional permissions off. The existing sign-in and closed-request filter still worked. Two source files each showed one unresolved discussion. Both shortcuts opened the correct line in the native Diff, and both banners were present after refreshing the request.

In OpenIDEA Local, a linked development build restored a single file's banner on refresh. In a split editor, switching between discussions and files preserved both shortcuts. Each opened the corresponding discussion in the native Diff. Closing one MR removed only its own markers.

## Codeup 0.6.0 Beta

The official OpenIDEA 0.1.63 macOS build installed the signed package from a
local catalog in two isolated profiles. Both installed WebAssembly files
matched the release build. Live checks used a sandbox repository.

- **Upgrade from 0.5.0.** The existing sign-in initially returned HTTP 401.
  Restoring the OAuth client ID and renewal time to the isolated profile let
  the plugin renew the session without a browser login. The in-place update
  preserved the five required permissions, the single optional permission
  `events`, the All filter with 15 requests and the open request's details.
- **Clean install.** With all six optional permissions off, the native MCP
  stdio client discovered 39 Codeup tools, listed 15 requests and read a
  closed request. Opening a changed file displayed the native Diff. Cancelling
  a title change in the IDE returned `cancelled` from `mr_write_status`.
  A separate read confirmed that the title was unchanged.

These release checks made no changes to the remote repository. They did not
exercise live writes, restricted accounts or Projex mutations. Codeup can
return HTTP 500 when removing the last subscriber. Verify the subscriber
list before retrying. See the [MCP migration table](../CHANGELOG.md#mcp-tool-names)
for the six renamed tools from 0.5.0.

## Codeup 0.5.0 Beta

The signed package passed a clean install and an in-place update on the
official OpenIDEA 0.1.63 macOS build in separate profiles. Both used the
same existing Yunxiao sign-in and read only from a sandbox repository.

- **Clean install.** With all six optional permissions disabled, the inbox
  detected the Git remote and showed ten requests. An already merged request
  opened with two changed files and one commit. The native Diff showed the
  selected file. The new request form and member picker opened successfully.
- **Upgrade from 0.4.0.** The five required grants and the previous selection
  of only `events` among the optional permissions survived the update. The
  closed filter, seven matching requests and the open MR returned without
  another login. The expired creation tab blocked submission. Reopening it
  from the inbox restored the local draft title and target branch. The
  description template menu and inbox refresh worked after recovery.

The package uses the same publisher key, plugin API and network permissions.
Check the [Git remote before upgrading](installation.md#install-the-signed-beta).
Automated tests simulated account changes, service errors, stale responses,
draft storage failures and rapid checkout changes. The desktop release checks
did not force token expiry, simulate an outage or write to Yunxiao.

## Codeup 0.4.0 Beta

The [IDE shortcuts](user-guide.md#ide-shortcuts) use the same API 1.26 SDK. The connected build adds optional IDE events and a host-derived URL handler grant. See [permissions](permissions.md#optional-capabilities). Network requests still use only the existing Yunxiao OpenAPI host. The preview retains storage-only access and omits the connected commands, event subscriptions and polling.

### Signed package on OpenIDEA 0.1.63

Two isolated macOS profiles installed the same signed package from a local catalog using the official desktop app. The fresh installation displayed all five marketplace screenshots and ran with only the five required grants. The live sandbox returned ten requests. The reviewer picker, native file comparison and new request form loaded successfully.

The upgrade from signed 0.3.0 retained the previous optional permission choices. Both new options were off until explicitly enabled. The existing sign-in, closed filter and open review worked without reauthentication. The expired creation tab blocked submission and prompted a reopen. Opening New MR from the same inbox restored the saved title and both branches.

These checks were read-only on Yunxiao. Automated tests covered credential renewal and rejected refresh tokens. The desktop checks did not force token expiry or change a remote MR.

### Development checks

On macOS, a linked development build in OpenIDEA Local restored an open MR
after restart and reused its tab when selected again. Closing and reopening
the MR updated the pending list. A five-minute check picked up an external
comment and delivered a notification. The detail tab loaded the new discussion
on manual refresh. The sandbox run also covered creation, diffs, resolving
discussions, approval and merging into a temporary branch. The Local host
required a manifest without the marketplace screenshot entries.

## Background reads

[#11698](https://github.com/l0ng-ai/openidea/pull/11698) lets the host run inbox queries, paging, counts, cached page refreshes, MR details and patch history, file trees, discussions, CI, branch comparisons and branch, member and label searches. The plugin keeps at most four requests in flight. A newer query replaces the previous one for that window or tab. Results are checked against the active list or comparison before display.

Account and repository lookups during restoration, MR commit history, individual commit diffs, attached labels, known work item relations and details, recent reviewers and repository templates also run in the background. Default branch discovery stays independent of interactive search. Each read job has a 60-second limit including queue time, subsequent requests and retries. The WebView waits up to 65 seconds.

Interactive sign-in, credential renewal, write validation and mutations still run in the invoking call. No additional permission or network domain is required.

## Review surfaces

- [#11842](https://github.com/l0ng-ai/openidea/pull/11842) embeds the [native review tree](https://github.com/l0ng-ai/openidea/pull/9620) and read-only Diff in the creation and detail tabs. The inbox and filters remain available.
- [#10618](https://github.com/l0ng-ai/openidea/pull/10618) supports discussions in a separate Diff editor. Publishing requires a connected, open MR on its latest target and source versions. The offline sample shows existing threads read-only. The embedded Diff does not send gutter clicks. Its tree toolbar offers a line and side picker for the current preview.
- The in-tab line editor previews both available sides at the requested line. Choose a side before publishing or saving a draft.
- **Go to comment line** opens the original side and line in the IDE. The plugin keeps the discussion transcript and line drafts in the tab.
- The inbox target branch filter and both creation fields share an anchored dropdown that searches Codeup. Author and reviewer filters share selection and paging with the reviewer controls on both MR pages. **+** adds people in a popup anchored to the button. **Edit reviewers** preselects existing reviewers.
- [#11940](https://github.com/l0ng-ai/openidea/pull/11940) keeps discussion progress across calls. Activity loads inline and global threads in parallel, including separate requests for open and resolved threads. Navigation to unresolved discussions skips resolved threads. The plugin publishes a complete result, releases requests on cancellation or tab closure, and discards superseded revisions. If all detached task slots are busy, reads continue without a progress task.

## Upstream UI support

- The connected build uses the [Git branch context menu](https://github.com/l0ng-ai/openidea/pull/7980) to open a draft with a verified Codeup source. It uses the existing Git read permission. The storage-only sample omits this menu.
- The [Tools submenu](https://github.com/l0ng-ai/openidea/pull/11169) exposes the creation and inbox actions. Find Action also lists each command.
- The connected package groups its [settings under Tools](https://github.com/l0ng-ai/openidea/pull/11968).
- [Call budgets](https://github.com/l0ng-ai/openidea/pull/10900) bound synchronous reads. Each host-managed background request has its own timeout.

The creation and detail tabs use OpenIDEA's [WebView theme variables](https://github.com/l0ng-ai/openidea/pull/9865)
for control colours, heights, corner radii and list density. Compact Mode changes
apply without reloading the form. The host renders [Secrets settings](https://github.com/l0ng-ai/openidea/pull/9841)
from the manifest. Both changes are upstream.

Browser session renewal requires the host implementation of
[form-encoded secret placeholders](https://github.com/l0ng-ai/openidea/pull/9676).
The SDK's mock expands and form-encodes secrets before passing the
request to the test handler. It redacts echoed secrets in the response.

## Desktop verification on API 1.26

On macOS, OpenIDEA Local built from upstream `ffee54d5` restored a sandbox MR.
The connected inbox filled the remaining status counts after showing the selected list.
Switching between Merged and All kept the review open. Automated checks returned
the merge requirements and source revision. The sandbox had no reported CI status,
so this run did not exercise polling an active pipeline.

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

## Signed 0.3.0 Beta on OpenIDEA 0.1.63

The 0.1.63 CLI checked both manifests and the signed connected package.
On macOS, the official desktop build installed 0.3.0 from a local catalog
in one isolated profile and upgraded the signed 0.2.0 release in another.
Both installations matched all 36 signed package files. Clearing `editor.read`
on fresh installation left only the five required grants. The upgrade
preserved the same grants and all four declined options.

The fresh install loaded the sandbox inbox after signing in again. A merged
request showed its discussions, both changed files and the native Diff.
The creation tab compared two remote branches and previewed three commits
and two changed files. After the upgrade, the inbox and the open request
loaded again, including the embedded Diff. This release check was read-only.
The write scenarios above used earlier development builds.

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

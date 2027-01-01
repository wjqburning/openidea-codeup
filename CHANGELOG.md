# Changelog

## 0.7.0 Beta

Requires OpenIDEA 0.1.64 with plugin API 1.27. OpenIDEA 0.1.63 users can stay on [0.6.0 Beta](https://github.com/wjqburning/openidea-codeup/releases/tag/v0.6.0). The publisher key, permissions and all 39 MCP tool names are unchanged.

- Switching IDE windows checks the visible inbox and MR with the existing cooldown and edit safeguards when `events` is enabled.
- With `events` and `editor.read`, a banner above matching source files shows the unresolved discussion count and opens the first marked line in the Diff.
- Refreshing discussions restores markers in matching open files, including a single tab. Codeup watches files before reading their contents and keeps each file's markers and banner independent.
- Switching between files and discussions keeps valid editor shortcuts working. Changing the comparison or editing the file invalidates old shortcuts.

## 0.6.0 Beta

Requires OpenIDEA 0.1.63 or later with compatible plugin API 1.26. The publisher key, plugin permissions and Yunxiao OpenAPI host are unchanged.

**MCP migration required.** The six tools shipped in 0.5.0 have all been renamed without aliases. Refresh tool discovery and update saved prompts, scripts and allowlists using the [migration table](#mcp-tool-names). The plugin now exposes 17 queries, two direct actions and 20 actions that require approval in the IDE.

**Known limitation.** Codeup may return HTTP 500 when removing the last subscriber. Check the current list with `mr_get` before making another change. Use the Codeup website if the subscriber remains.

### Incremental review and MR management

- Added nine MCP tools for review checkpoints, activity snapshots, verified work item relations, draft publication, WIP, subscribers and repository label creation. The connected plugin now provides 39 tools.
- Extended `mr_review` with explicit draft selection. The IDE previews the content and rechecks every selected draft. Reviews without a selection keep all drafts private.
- Extended `mr_create` with reviewers, subscribers, work items, labels, WIP and optional Codeup AI review. A partial receipt keeps the new MR number when follow-up changes fail.
- Preserve subscribers when a new request advances from review to merge-ready.
- Refresh the affected review after MCP writes, including private drafts, without interrupting edits.
- Discard stale review and inbox responses after writes and allow retrying failed refreshes.
- Open external file links against the latest comparison and keep the review usable when a file or line is missing.
- Check the actual subscriber list after a clear request and report when Codeup leaves subscribers in place.

### MCP review actions

- Added repository member and label queries and fourteen actions for draft editing and deletion, public discussions, MR creation and updates, reviewers, labels, review decisions, closing, reopening and merging.
- Confirm each new action in the IDE. Check the outcome with `mr_write_status`. The plugin rechecks the account and target, preserves the source branch and keeps unselected drafts private.
- Added `revision` to `mr_get` and revision-specific keys to draft and discussion queries. See the [agent workflow](docs/user-guide.md#request-changes-from-an-ai-agent).

### MCP tool names

The table covers six published tools and seven tools previously available only in development builds. Names now start with `repo_` or `mr_`.
The prefix `wjqburning_codeup__` stays the same. Old names are no longer
accepted. Refresh tool discovery and update saved prompts, scripts and
allowlists. For example, replace `wjqburning_codeup__get_mr` with
`wjqburning_codeup__mr_get`. Renaming does not change arguments or permissions.

| Previous name | New name | Previously available in |
| --- | --- | --- |
| `list_repositories` | `repo_list` | 0.5.0 Beta |
| `list_mrs` | `mr_list` | 0.5.0 Beta |
| `list_mrs_for_current_branch` or `get_current_branch_mr` | `mr_list_for_current_branch` | Development builds only |
| `get_mr` | `mr_get` | 0.5.0 Beta |
| `open_mr` | `mr_open` | Development builds only |
| `list_mr_versions` | `mr_version_list` | Development builds only |
| `list_mr_commits` | `mr_commit_list` | Development builds only |
| `list_mr_files` | `mr_file_list` | 0.5.0 Beta |
| `get_mr_file_diff` or `get_mr_diff` | `mr_file_diff` | Development builds only |
| `get_mr_checks` | `mr_checks_get` | 0.5.0 Beta |
| `list_mr_comments` | `mr_comment_list` | 0.5.0 Beta |
| `list_mr_draft_comments` or `list_mr_drafts` | `mr_draft_list` | Development builds only |
| `create_mr_draft_comment` | `mr_draft_create` | Development builds only |

See the [MCP guide](docs/user-guide.md#read-codeup-from-an-ai-agent) for examples.

## 0.5.0 Beta

Requires OpenIDEA 0.1.63 or later with compatible plugin API 1.26. The publisher key, permissions and Yunxiao OpenAPI host are unchanged.

- Detect repositories from the open project’s Codeup Git remotes only. The plugin no longer reads manual repository or organization overrides. Check the remote before upgrading if you relied on either setting.
- Keep new MR forms locked until the local draft loads and offer a retry when storage fails.
- Keep the last verified inbox read-only during temporary connection failures. Recheck account and list access before resuming, and clear stale review indicators while offline.
- Open pending review notifications once after reconnecting to the same checkout and query. Follow the latest active file during slow switches and keep pending filters in their original checkout.
- Check additional status batches for older list responses missing MR states.
- Find local comparison and worktree review in the source branch menu and plugin permissions in the status bar. Keep both archive downloads without checkout commands.
- Use one description template menu and a separate commit notes button. Keep the AI review option on creation. Use **Open in Codeup** for web-only AI actions on existing requests.
- Remove the performance report and its per-request timing data.

## 0.4.0 Beta

Requires OpenIDEA 0.1.63 or later with plugin API 1.26. The connected build adds optional IDE events and Codeup link handling. Existing OpenAPI network access is unchanged.

- Detect expired creation tabs after a plugin update. Reopen the same repository and creation entry point to recover a saved draft without overwriting it.
- Review a selected revision in a separate detached Git worktree. Verify the revision and working tree before reopening an existing checkout.
- See the current branch’s matching MR and unresolved discussions in the status bar. Show discussion markers on matching local source files.
- Check for duplicate open requests during creation. Keep the default target available if the current branch lookup fails.
- Choose which private drafts to publish with a review. Track read status, reuse recent searches and preload likely next pages or details.
- Route Git popup actions to the selected checkout and follow editor changes during initial load.
- Show the same member information in author, reviewer and subscriber pickers. Mark your account and distinguish matching names by email or account when available.
- Recheck the inbox and visible MR details on return. Invalidate saved list results across scopes while keeping their filters.
- Share queue wakeups across concurrent detail reads and discard obsolete branch and pending review results after writes.
- Open current-repository MR links and search loaded titles or request numbers in Search Everywhere. Open a request beside the editor and restore detail tabs on restart.
- Add Git branch, commit and file actions, local revision comparison, permission shortcuts and actionable creation notifications.
- Show pending reviews in the stripe and status bar. Add optional Git and settings events, five-minute refresh and review reminders.
- Switch between Codeup repositories in a workspace, browse repositories in the clone dialog and query MRs with six read-only MCP tools.
- Separate browser sign-in and renewal in the OpenIDEA Local build from the marketplace installation.
- Include five sample screenshots in the package for marketplace listings.

## 0.3.0 Beta

Requires [OpenIDEA 0.1.63](https://github.com/l0ng-ai/openidea/releases/tag/v0.1.63) with plugin API 1.26. [Installation and upgrades](docs/installation.md#install-the-signed-beta) use the existing publisher key. The required and optional permission sets are unchanged from 0.2.0.

### Inbox and creation

- Load inbox pages, counts, MR details, changed files, discussions, checks, picker results and branch comparisons in the background on OpenIDEA 0.1.63. Switching a query discards its previous results.
- Restore the inbox and open requests in the background. Load commit history, individual commit diffs, labels, linked work items, recent reviewers and templates without blocking the editor.
- Keep default branch discovery independent of search and cancel queued or running reads after 60 seconds.
- Open inbox scopes or start an MR from Tools. Configure an unlinked project from the inbox.
- Start a separate draft from a local or remote Git branch after checking the repository and published source. Resume drafts without losing edits.
- Share searchable branch dropdowns and anchored member pickers across the inbox and both MR tabs. Select matching members in bulk and reset filters from the scope menu.
- Sort by creation or update time and filter by creation date. Apply labels on Codeup before paging and counting results.
- Restore loaded pages and scroll position per scope. Fill the pane automatically and pause paging if a page repeats.
- Fit status tabs to their counts and place the scope menu alongside the IDE window controls. Show the first page before fetching the remaining totals.
- Keep filters open and previous counts visible during refresh. Recheck list membership after changes to status, reviewers or labels.
- Wait for branch selection and pending description inserts before submission. Limit unfiltered reviewer assignment to repository members.

### Reviewing changes

- Embed OpenIDEA's native review tree and Diff in creation and detail tabs using API 1.26. Keep the inbox visible when browsing files.
- Double-click a commit to compare it with its first parent. Compare changes since the last review and remember read marks, file selection, filters and panel layout.
- Use shortcuts to navigate files and discussions. Highlight quick search results in the inbox and review trees and copy review references.
- Jump from mapped activity or discussions to the corresponding side and line in the IDE Diff. Follow mapped comments across versions and flag outdated threads.
- Publish or draft line comments from the embedded file toolbar. Compose comments and replies with Markdown preview. Recheck the latest comparison before accepting new line comments or drafts.
- Read, reply, resolve and reopen discussions in native Diffs. Keep unresolved counts on individual MR tabs.
- Keep unsent replies tied to their original comment. Restore the selected thread after replies and status changes, or move to the next remaining unresolved thread when filtering.

### Activity and collaboration

- Edit titles and Markdown descriptions in place. Manage reviewers, labels and work items beside their sidebar controls, including on merged and closed requests.
- Manage subscribers, show reactions and distinguish comments from votes. Filter activity by file, patch or resolution and expand long histories in batches.
- Show merge and closure outcomes, revert availability and a copyable merge SHA. Keep discussions visible when hiding secondary updates.
- Show check runs, trigger users, invalidated checks and confirmed HTTPS build links.
- Offer remote source branch deletion with confirmation at merge or afterwards. Keep the branch by default and check that it exists before offering deletion.

### Loading and recovery

- Restore the inbox query and reconnect MR tabs after idle plugin reclamation without replaying writes. Isolate reviews by window and invalidate stale comparisons on revision changes or tab closure.
- Keep the current review visible during background refreshes. Preserve navigation links on failure and show cancellable progress while loading discussions.
- Reuse current discussions and check results, refresh running checks while visible and defer sidebar requests until needed. Limit reads to the remaining OpenIDEA call budget.
- Provide a separate offline sample build for trying the workflow without a Codeup account.

## 0.2.0 Beta

The signed [0.2.0 Beta](https://github.com/wjqburning/openidea-codeup/releases/tag/v0.2.0) targets [official OpenIDEA v0.1.60](docs/compatibility.md).

- Restore reopened merge requests to matching inboxes without a manual refresh.
- Use the reviewed commit history for the **Commits** count, including after a merge.
- Refresh the existing editor tab title when a merge request is renamed.
- Preserve the original comment text when resolving or reopening a discussion so Codeup accepts the update.
- Replace copied description text with five original Markdown templates and include the license and third-party notices in the package.
- Keep the inbox waiting through browser authorization and check the active account before sending changes.
- Use one Codeup package for development and testing in the IDE. Synthetic responses are limited to automated tests.
- Detect the current project's Codeup remote and refresh the MR inbox with repository-specific filters.
- Create merge requests and review them in separate editor tabs with version comparisons, discussions and automated checks.
- Embed the file tree and Diff in the plugin and offer opt-in Git conflict checks and local resolution.
- Document installation, account setup, permissions, known limitations and [sample screens](docs/screenshots/README.md).

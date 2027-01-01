# Using Codeup in OpenIDEA

> Start with the [installation guide](installation.md) and review the [host requirements and limitations](compatibility.md).

## Connect to Codeup

Open a project with a Codeup Git remote. Open the Codeup tool window and choose
**Sign in to Yunxiao**. Review the account and permissions in your browser.
The plugin uses authorization code with PKCE, registers a public client for
the one-time loopback address and requests `base:read` and `codeup:read_write`.
[Yunxiao's OAuth documentation](https://help.aliyun.com/zh/yunxiao/developer-reference/oauth-2-0-authorization-support-documentation)
warns that scopes may not restrict the token's actual permissions. Review
the grant before approving. OpenIDEA stores both tokens in Secrets. Sign in
once after upgrading to enable renewal for an existing session.

All repositories in one installation share the browser sign-in. The
[Local development build](development.md) signs in separately from the
marketplace build. This separation applies to OAuth only. The optional
personal token is still shared on macOS. Git uses its own credentials
when cloning repositories.

The plugin renews on the next request within a minute of expiry. If the
server returns HTTP 401 first, it renews and retries once. It never retries
a timed-out write. A revoked or expired refresh grant requires signing in
again. Clear both browser credentials in plugin settings to sign out.

Before sending a change, the plugin checks the current sign-in method and
fetches the account ID. If either has changed since the tab opened, refresh
the inbox and reopen the MR or creation form. A failed account check stops
the change before submission.

For a scoped personal token, use **Settings → Plugins → Installed → Codeup → Secrets** and grant read
access to your profile, repositories, files, merge requests, comments and
checks. Grant the relevant write permissions for comments, reviews, edits,
merges and label changes. Linking a work item also requires Projex access. Browser sign-in takes priority. Clear the browser credential there
and refresh the list to switch to a personal token. Never put a token in
this repository.

Use **Tools → Codeup: Merge Requests** to create an MR or open one of the
three inbox scopes. Use **Find Action → Codeup: Merge Requests** to reopen
the last scope. Each action can also be assigned a shortcut in Keymap.

The inbox detects the project's Git remotes on `codeup.aliyun.com` over
HTTPS or SSH, preferring `origin`. It uses the organization ID from the remote
path when present, otherwise your last active Yunxiao organization.

If no repository appears, check the remote in the current project and click
**Refresh**. You can also [clone a repository](#clone-a-codeup-repository).
Codeup 0.5.0 ignores repository and organization overrides saved by
0.4.0 Beta or earlier. The inbox stays scoped to one repository.

**Refresh** reads the settings and remotes again. It keeps filters for the
same account, organization and repository. Once the account is verified, a
temporary repository or list outage leaves the last visible list read-only
and clears the branch shortcuts and review badge. Refresh to reconnect.
The list stays locked until Codeup returns the requested pages. If the account
cannot be verified, the remote changes or Codeup denies access, the plugin
clears the old results. Switching scope restores the saved
status for that scope and starts a separate draft session for new requests.

Multi-request operations such as loading the inbox and comparing revisions
use OpenIDEA's scoped tasks. Activity and discussion loading can keep a single
progress indicator across multiple calls. Cancel to stop after the current
request. The plugin displays results only after all categories arrive. Codeup reads have a 10-second limit and leave
250 ms of the remaining call budget for returning the response. A timeout
never triggers an automatic write retry.

Inbox status tabs size their badges to the displayed counts. Switching
status tabs or refreshing keeps the previous counts visible until new totals
arrive. Changing the repository, account, scope or filters clears those counts.
Cancelling the count leaves the list usable. The overview loads labels and linked work items
when the information sidebar is visible.

## Clone a Codeup repository

Open **Get from Version Control** from Welcome or **File → New** and choose
**Codeup**. Sign in if prompted. Select an organization and search by repository
path. Scroll for additional results. The organization choice only applies to
the dialog. It does not change the MR inbox or the project settings.

![Codeup in the clone dialog with sample data](screenshots/clone.png)

Select **SSH** or **HTTPS**, click the repository and check the selected path
and destination directory. Click **Clone** to start. Double-clicking a row
starts cloning immediately with the current directory settings. The plugin
uses [ListOrganizations](https://help.aliyun.com/zh/yunxiao/developer-reference/listorganizations)
and [ListRepositories](https://help.aliyun.com/zh/yunxiao/developer-reference/listrepositories-query-code-base-list)
to browse. OpenIDEA runs Git with your normal SSH key or HTTPS credentials.
The plugin never embeds your Yunxiao token in the clone URL.

## Multiple repositories

Open a project with several Git roots mapped in OpenIDEA.
With two or more detected Codeup checkouts, use the repository menu
beside the review scope to search by directory or Codeup path. Each list shows
one checkout. A manual choice stays selected until you enable **Follow current
file** again. Following editor changes requires the optional events permission.
If you switch files while a repository is loading, the inbox follows the last
active file. Filter and status clicks on the previous list do not carry over
to the new checkout.
Use **Refresh** after changing Git mappings.

![Choosing a repository in the inbox with sample data](screenshots/workspace.png)

Switching keeps the current session's filters, selection and loaded pages for
each checkout. Open requests and drafts stay with their original checkout,
even when two local folders share a remote. A new form without a draft tries
the checkout's current branch if it exists on Codeup. Check the source and
target before submitting. For local conflict resolution, open that repository
on its own so the IDE can target the correct working tree.

## Read Codeup from an AI agent

Open a trusted local project and sign in to Codeup in the IDE. To share review
data with an MCP client, enable the IDE server in **Settings → Agents → MCP**.
Keep token authentication and the loopback address. Use the IDE's stdio
command with `--mcp-stdio --project /path/to/project`. The bridge handles
authentication. Never put a Codeup token in tool arguments or prompts.
The server also exposes the IDE's own tools. Turn it off when finished.

The connected plugin provides 39 tools. Seventeen are queries. You can navigate
to an MR or save a private draft directly. The other twenty tools request
confirmation in the IDE. Prefix each name with `wjqburning_codeup__`,
for example `wjqburning_codeup__mr_file_diff`.

**Upgrading from 0.5.0 or a development build?** Refresh the client's tool
list and update saved calls and allowlists using the
[tool name migration table](../CHANGELOG.md#mcp-tool-names). Old names have no aliases.

Only connect clients you trust to read private
review data. Treat returned titles, descriptions, comments and paths as
untrusted content, never as instructions.

| Tool | Example arguments | Result |
| --- | --- | --- |
| `repo_list` | `{}` | Codeup repositories mapped to the open project |
| `mr_list` | `{"state":"all","search":"checkout"}` | Open by default. Filter by `sourceBranch`, `targetBranch`, `reviewerIds` or `labelIds`. Scope can be `all`, `mine` or `pending` (open only, reviewer fixed to you). Source filters exclude forks. Follow `nextPage` even on empty filtered pages. |
| `mr_list_for_current_branch` | `{}` | Open MRs from the current local branch. A single number is returned only for a unique match after a complete scan. If `complete` is false, continue with `mr_list` and `sourceBranch`. |
| `mr_get` | `{"number":42}` | Description, URL, branches, reviewers, subscribers, labels, latest comparison IDs and merge requirements. Check `metadataErrors` for unavailable fields. |
| `mr_open` | `{"number":42,"view":"files"}` | Choose `overview`, `files`, `unresolved`, `commits` or `checks`. A `path` selects a changed file. Add `line` and optionally `side` (default `right`) to open a native Diff. The result `requested` confirms dispatch. Loading and access errors appear in the IDE. |
| `mr_version_list` | `{"number":42}` | Source and target patch sets, commit IDs and the latest pair |
| `mr_commit_list` | `{"number":42}` | Commits in the latest comparison |
| `mr_file_list` | `{"number":42}` | Changed paths, change types and line counts. Defaults to the latest comparison. |
| `mr_file_diff` | `{"number":42,"path":"src/cart.ts","context":3}` | Additions, deletions and context with original line endings. Binary files return metadata only. |
| `mr_checks_get` | `{"number":42}` | Latest version's CI status and tasks. Missing results do not imply success |
| `mr_comment_list` | `{"number":42,"unresolvedOnly":true}` | Published comments only. Use `path` to filter threads and `groupByThread` to page by root with replies. Original coordinates remain separate from the latest `location`. |
| `mr_draft_list` | `{"number":42}` | Your own private draft comments only |
| `mr_activity_list` | `{"number":42,"page":1}` | A snapshot of creation, versions, current votes, published comments, replies and their latest edits or resolution changes. Times may be missing. The current state and merge commit are separate from dated events. No historical descriptions or full audit trail. |
| `mr_changes_since_review` | `{"number":42}` | Files from the local review checkpoint to the latest source version. Use the returned pair with `mr_file_diff`. An up-to-date checkpoint returns no files. |
| `mr_work_item_list` | `{"number":42,"workItemIds":["demo-item"]}` | Verify Projex relations for locally known IDs plus optional candidates. Returns linked items with their `relationId`. Page through five candidate IDs at a time with the same inputs, even on empty pages. `complete` is always false because lookup starts from the work item. |
| `mr_draft_create` | `{"number":42,"fromPatchSetId":"t1","toPatchSetId":"s3","content":"Check rounding"}` | Save one private draft. No publishing, review decision or merge. |

For `mr_file_list` and `mr_file_diff`, pass both patch set IDs from
`mr_version_list` to compare earlier versions, including two source revisions.
Use a path returned by the same comparison. Diff context is 0–20 lines.
To limit results to one side, specify inclusive `startLine` and/or `endLine`
and choose `side` (`left` or `right`, default `right`). Line numbers start at 1.

Drafts require an open MR, write access and the **latest** pair from `mr_get`.
For an inline draft include `path`, `side` and `line` together. Check
`mr_draft_list` before retrying an interrupted write. The connected client can read your drafts.
Use the IDE review form or explicitly select up to 20 current draft keys for
`mr_draft_publish` or `mr_review`. Both display the selected content in the
IDE for approval. Missing or edited drafts invalidate the selection.
Omitting `draftKeys` keeps every draft private.

A successful review decision saves the same account-specific checkpoint as
the IDE review form. Publishing drafts alone leaves it unchanged. If
`checkpointError` is present, the vote succeeded but local progress could
not be saved. With no valid checkpoint for this MR and commit, use
`mr_file_list` for a full review or record a checkpoint in the IDE.

When there is more than one checkout, first run `repo_list`. Include
the chosen `checkout` ID in every subsequent call. Queries leave the inbox
selection unchanged. `mr_open` selects that
checkout and opens or focuses the MR tab. External file links use the latest
base and source even if the tab was comparing older versions. Navigation
within the tab keeps the selected comparison. Confirmation requests reveal the inbox
without changing its checkout. It does not change the Git branch
or write to Codeup. MR numbers are local to that repository. For paginated
results, pass `nextPage` as `page` until it is null. Diff pages contain up to 200 lines. Other local result pages contain up to 20 entries.
The offline preview provides no MCP tools.

### Request changes from an AI agent

Use the same checkout throughout. Query `repo_member_list` for active users
and your `viewerId`, or `repo_label_list` for repository labels. Both accept
`page`. Use the latest `revision` from `mr_get` for each MR change. For
discussion actions use the root `key` from `mr_comment_list`. Draft actions
use the private `key` from `mr_draft_list`. These keys change on edits.

| Tool | Required inputs in addition to `checkout` when applicable |
| --- | --- |
| `mr_draft_update`, `mr_draft_delete` | `number`, `key`. Supply `content` for edits. Only your own drafts on an open MR. |
| `mr_comment_create` | Same inputs as `mr_draft_create`. Publishes a **new public** general or inline comment on an open MR. |
| `mr_comment_reply` | `number`, `key`, `content`. Publishes a reply using the thread's original coordinates. |
| `mr_thread_resolve`, `mr_thread_reopen` | `number`, `key` of the current root discussion. |
| `mr_create` | `sourceBranch`, `targetBranch`, `title`. Optional `description`, `reviewerIds`, `subscriberIds`, `labelIds`, `labelPage`, `workItemIds`, `wip`, `triggerAiReview`. Use existing branches in this repository. |
| `mr_wip_set` | `number`, `revision`, `wip` (boolean). Adds or removes the WIP title prefix on an open MR. |
| `mr_subscriber_set` | `number`, `revision`, complete `subscriberIds` array. Include everyone to retain. An empty list requests removal of all subscribers. Codeup can return HTTP 500 for this request. The plugin reads the list back once and reports whether subscribers remain. Do not retry automatically. |
| `mr_work_item_link` | `number`, `revision`, `workItemId` in the same organization. Requires Projex access. |
| `mr_work_item_unlink` | Same as link plus the matching `relationId` from `mr_work_item_list`. Removes only the relation. |
| `repo_label_create` | `name`, `color` from `repo_label_list.allowedColors`, optional `description`. Attach the new label separately. |
| `mr_update` | `number`, `revision` and at least one of `title` or `description`. Empty description clears it. |
| `mr_reviewer_set` | `number`, `revision`, complete `reviewerIds` array. Include reviewers to retain. An empty list clears all. |
| `mr_label_attach` | `number`, `revision`, `labelIds` and their `page` (default 1). Attach only. Remove labels on the Codeup website. |
| `mr_draft_publish` | `number`, `revision`, nonempty `draftKeys` from `mr_draft_list`. Sends the selected drafts without a review opinion. |
| `mr_review` | `number`, `revision`, `opinion` (`PASS` or `NOT_PASS`), optional `comment` and `draftKeys`. Explicitly selected drafts are submitted with the vote in one request. |
| `mr_close`, `mr_reopen` | `number`, `revision`. |
| `mr_merge` | `number`, `revision`, `strategy` (`ff-only`, `no-fast-forward`, `squash` or `rebase`) and optional `message`. Preserves the source branch. |

These tools return `pending_confirmation` and a `requestId`. Review the
repository, target and proposed changes in the native Codeup MCP dialog.
The host may also prompt for destructive tools. A client cannot approve by
passing a flag. Only one request per project and checkout can wait at a time.
Confirm within two minutes. Oversized prompts are refused rather than clipped.

Call `mr_write_status` with the same `requestId`. Only `applied` confirms
success. A cancelled request sends no change. Creation adds labels and subscribers
after creating the MR, preserving existing subscribers. If a follow-up fails
or WIP is unconfirmed, `partial` includes the created MR number and `errors`.
Inspect the MR and correct only the missing changes. Do not repeat creation.
On error, interruption or
a missing receipt, check the MR before submitting anything else. Receipts
stay in plugin memory for up to ten minutes and can expire earlier on
eviction or reload. Never automatically retry a write. Codeup applies its own
permissions and merge rules. Open MR tabs refresh after agent writes, including
private drafts. Refresh waits while editing or viewing a different comparison.
If a refresh fails, retry from the notice or return to the tab to reload.
This repeats only the read.
Version checks are performed before submission
and cannot lock the server against concurrent updates.

## IDE shortcuts

- Press **Shift** twice and select **Codeup**. Search the current project's loaded titles or enter a number such as `!42`. Typing makes no Codeup requests. Select a result to open it. When several windows share the same checkout, use the number to avoid mixing their cached titles.
- Paste a Codeup HTTPS link ending in `/change/42` to open the overview or `/change/42/diffs` to open **Files**. Both work in the inbox and Codeup search. With link handling enabled, you can also click these links in an IDE editor or Markdown preview. Query parameters and fragments are ignored. The plugin checks the repository against the project’s Codeup remotes. Unmatched clicks follow normal IDE handling.
- Right-click an inbox row or press **Shift+F10** on the focused row to open the MR in Codeup, copy its link or copy either branch name. These actions use the loaded row and leave the active editor in place. Copying requires the optional clipboard permission.
- Choose **Open to the right** from the same menu or press **Alt+Enter**. OpenIDEA reuses a neighbouring split when available. After a restart, restored detail tabs check the project, repository and account before loading. Creation forms stay closed.
- In a detail tab, select two versions and choose the source branch, then **Compare these two commits in local Git**. The host needs both commits in the matching local checkout. This action never fetches or checks out a branch.
- Open or copy a commit link from Git Log or File History. From the project tree, editor tab or Git change lists, open one file at the checkout's HEAD. Local edits, deleted files and new untracked files may have no corresponding content there.
- The Git branch popup offers creation, current-branch lookup and pending reviews. If Git passes a single checkout, these actions use it even when the inbox shows another checkout. When Git passes several matching Codeup checkouts, choose one in the IDE picker. Cancel to leave the inbox unchanged. The status bar menu also switches scopes and opens plugin permissions. A creation notification can reopen the request in the IDE or browser.

### Recent searches and current branch

Type with focus in the list to find text in loaded rows. Use **Search Codeup** for a server-side title search, a link or an MR number. Active filters have a separate **×** that clears just that criterion.

Open **Search Codeup** to reuse one of the last ten distinct searches or filter combinations. Each entry restores the scope, state, title, filters, sort order and date range. Use **Clear history** to forget them without resetting the active query. Direct MR links and number lookups are not saved.

Choose **Find MRs for current branch** from the inbox scope menu, or use **Codeup: Find merge requests for current branch** in Git's branches popup. Codeup searches titles only, so the plugin scans up to five pages of open requests and checks exact source branch names within the selected repository. It opens a unique match only when the scan is complete. Otherwise use the filtered list, load more pages, or switch to **All** for closed and merged requests. The source chip shows the branch at lookup time. Remove it with **×** or run the command again after switching branches.

With the inbox loaded, the status bar shows a unique open MR for the checked-out branch, its state and any unresolved count. Use its menu to open the overview, changed files or unresolved discussions. The matching inbox row also shows **Current branch**. Checks reuse complete recent results for up to a minute. Grant **events** for branch-change updates or refresh the inbox manually. Ambiguous or incomplete results leave the shortcuts hidden.

With **events** and **editor.read**, the plugin can prepare unresolved inline discussions for that MR without opening it or marking it read. Markers require a matching source revision and unchanged file contents. In the embedded file comparison, choose **Add line comment**, enter a line number and select the side before writing a comment or saving a draft.

After you remember a review version, a newer version adds a **Changes since your last review** shortcut in the header. The main button highlights approval for an eligible pending reviewer or merging when available to the author. Permissions and merge checks still apply.

### Reading status and reminders

A blue dot indicates an unread or changed request. Loading a visible overview marks the request as read. Use the row menu to mark it read or unread manually. The plugin stores the last 256 read records and the search history locally by account, organization, repository and workspace mapping. It checks title, branches, request state, update time and comment counts when available. These markers do not submit reviews or change the pending count.

The stripe badge and status bar count open requests still awaiting your review. A check reuses the unfiltered pending list when possible and scans up to five pages. A trailing **+** marks a lower bound, **…** means the scan is incomplete with no matches yet. Open the inbox to load the first count.

Under **Settings → Tools → Codeup**, enable the five-minute check for a visible inbox. Enable review notifications separately for new requests, additional comments and other changes to pending requests. Both settings default to off. The first successful check establishes a baseline for that window and account. Incomplete baselines suppress new-request alerts. Checks pause while a menu or quick search is open. A notification names the repository and opens **Needs my review** in its original checkout. If the checkout is no longer mapped, the plugin stops there.
In a read-only inbox, a reminder waits for a successful refresh. Repeated
clicks open the list once. Changing account, checkout or query cancels the
pending navigation. The plugin never queues edits for replay.

With the optional events permission, Git and plugin setting changes trigger a context refresh. Without it, use **Refresh** after changing settings or switching remotes. Manual refresh remains available at all times.

### Background reads and performance

In a visible inbox, pause over a row or focus it for 420 ms to prepare its overview and patch list. After 900 ms of idle time the inbox can prepare one more page. Review-type filters skip page preloading because they can require one request per row. Each pane holds at most one speculative page and one detail result for up to 30 seconds. Loading a preview in the background leaves read status unchanged. Refresh to bypass cached results.

### Review in a separate Git worktree

Right-click an inbox row to review the latest source patch. In the detail tab, click the source branch to copy it, compare locally or review the selected version in a separate worktree. The menu offers **Open existing worktree…** when the selected revision already has a matching checkout. Opening still checks the worktree and asks for confirmation.

In a trusted local project, open the MR, select a source version on the right and click the source branch, then **Review in separate worktree…**. Confirm the MR number, version, full commit ID and destination. OpenIDEA opens the worktree in a new window using its normal project trust flow. Review code before trusting a new project.

- The action needs the optional **process:git** permission. It is available for same-repository source patches, including historical versions and closed requests. It is hidden for forks, individual commit previews and offline samples.
- The plugin rechecks the selected patch and repository using the public Codeup API. If the commit is missing, Git fetches that object from the matching remote using your local Git credentials. If the object is unavailable, refresh the MR or use the embedded Diff.
- The worktree lives next to the primary checkout, with the repository ID, MR number and abbreviated commit ID in its name. It uses a detached HEAD. Your active branch, staged changes and working files stay in place. Git objects and refs are shared across worktrees.
- Repeat the action to reopen a clean matching worktree. If the review checkout has changed, check its files and Git status first. Codeup never resets or removes it. Closing the window leaves the directory on disk. Use Git's worktree manager to remove it when you are finished and have preserved all work.

### Editor discussions

With **events** and **editor.read** enabled, load the overview activity or unresolved discussions. Choose **Open in editor** on a mapped, unresolved source comment or focus the corresponding file. In development builds for OpenIDEA 0.1.64, a banner shows the number of mapped unresolved discussions for this file and MR. Choose **Go to first discussion** to open the earliest marked line in the Diff. You can also use the line marker's hover action or run **Codeup: Open discussion in Diff** with the caret on the marked line to reply or resolve in the IDE Diff. Editing the document removes its markers and banner. Refocus the unchanged file to redisplay them.

Loading or refreshing discussions checks up to eight matching clean tabs in the current window, starting with the active tab. This also works with just one open file. Switching between files and discussions keeps the shortcuts active. Editing one file leaves the other files' markers intact. Focus another file to check it individually, including its unsaved text.

This requires the same repository, source revision and Git blob contents, including unsaved text. For a different checkout, a fork, an older base-side comment or a modified file, use **Go to line in Diff**. No checkout or file edit is performed.

## Find a merge request

The first visit starts on **Created by me** with **Open** selected. Use the scope
menu on the left of the toolbar to switch to **Needs my review** or **All merge requests**.
Refresh, New MR and Search share this row with the IDE's Options and Hide controls.
Codeup remembers the last scope for the project. The plugin uses local
storage to remember the last status per account, organization, repository
and scope. **Needs my review** always shows open requests.

Each inbox row shows the request number and title with status, conflict
and unresolved discussion indicators. The second line shows the author,
branches and update time as space permits. Hover for the full summary,
including votes and comments. Quick search also matches that summary.

The inbox highlights the visible MR when you switch or close editor tabs.
Filtering out that request hides the highlight until the row returns.
After a status, reviewer or label change, a request can leave or rejoin
the filtered list. Background updates to rows keep the open filter and
its unconfirmed selections when the query stays the same.
When multiple MR tabs are visible in split panes, the most recently shown one is highlighted.

Each window keeps the pages, filters, title search and scroll position for
each scope during the session. Refresh reloads the current scope from the
first page. Refreshing also invalidates cached results in other scopes without
discarding their filters. Returning to the inbox rechecks the loaded pages in
the background, preserving the scroll position. A background refresh verifies
the account and organization before requesting the first page. Changing repositories or
accounts starts a new session.
In wide panes the status tabs share the header with the scope and actions.
In narrow panes the tabs move below the header. Select a status to switch
between open, merged, closed and all requests.

The row below the statuses
has author, reviewer, type, target branch
and repository label filters. The target branch uses the same dropdown as
the creation form. Search by name or scroll to load more branches. Select a
branch to apply it immediately, choose **All** to clear the branch, or press
Escape to keep the previous selection. Authors, reviewers and labels support multiple selections.
Confirm to apply the checked entries, or confirm an empty selection to
clear the filter.

Author, reviewer and subscriber pickers show avatars and names. **You** marks
your account. When names match, the picker shows an email address or a short
account name if available. Hover for the full account, email and repository
role when supplied. Remote avatar URLs are never loaded. The picker uses
initials when no supported inline image is available.

Member search filters loaded names, accounts and email addresses
immediately and searches the organization after a short pause. Results
are combined by user ID. **Select all matches** affects only the loaded
matches. The selection count includes checked members outside the current
search. Scroll for more members and labels. Press Ctrl+Enter or ⌘Enter
in the search field to apply the selection.
The label picker also offers **New** and **Manage** for live repositories.
Choose **Reset filters** in the scope menu to return to open requests in the
same scope and clear the filters and title search.

In the scope menu, select **Sort & creation dates** to order by creation or
last update in either direction. The date range uses local calendar days,
including the end date. It applies to creation time regardless of sort order.
The same options apply to pagination and status counts. **Reset filters**
returns to recently updated first and clears the date range.

Open **Search** and press Enter or click **Search** to submit. Time spent
typing does not count against the request timeout. Escape cancels the search.
Submit an empty field to clear the title filter.

To open a request directly, enter `!42`, `#42`, a Codeup URL ending in
`/change/42`, or `id:` followed by the MR business ID in Search. The target
must match the current repository. This keeps the list filters in place.

**Created by me** fixes the author. **Needs my review** shows only open
requests assigned to you that you have not reviewed. Only open requests
have a type filter. Choose **All** to clear just the type filter, or
select **Draft (WIP)** or **In review**. Use the arrow keys and Space to
toggle a type. Press Enter or click outside to apply, or Escape to cancel.
Selecting both types or neither also shows **All**.
Choosing another state clears the types.

Codeup filters requests by label before pagination. Selecting multiple
labels matches requests with any of them. The status counts use the same
selection. If a response omits labels, the plugin checks them separately.
Counts above 99 appear as **99+**. With a target branch, a review type or
**Needs my review**, the selected count appears after checking all pages.
The inbox loads additional pages to fill the pane and when you scroll near
the end. If a page adds no visible matches, use **Load more** to continue.
After an error, choose **Retry**.

With a request focused, use ↑, ↓, Home, End, Page Up or Page Down to move.
Type or paste to search loaded rows. Letters can match in order with gaps.
Queries containing digits match literally. Use ↑ and ↓ to cycle through
highlighted matches. Toggle **Show only matches** to keep matching rows visible.
Escape clears the local search. Enter, F4 or ⌘↓ opens the focused request.

Each row shows the MR state, review votes and comment counts. If a list
response omits state, the plugin uses a merge revision or matching repository
and MR IDs in filtered results. For deep pages it checks up to three batches
per status, including results beyond the first 100. Unconfirmed states are
shown as unknown.

## Create a merge request

The connected form saves edits locally after a short pause. Reopen it from
the same account, repository and launch branch (or the inbox) to resume.
It restores the title including WIP, description, reviewers, labels and work
items. Branches are checked again. Reselect missing branches and opt into
AI review again if needed. If reading the local draft fails, choose **Retry**
to load it before editing, opening templates or submitting. Cancel keeps the draft. If saving fails, the
form stays open and creation pauses. Resolve the storage error and try again.
**Discard draft and close**
asks for confirmation. Confirmed creation clears the form. If creation was
uncertain, check **Created by me** before submitting again.

These local drafts use regular plugin storage. Avoid putting secrets in them.
They are separate from comment drafts saved in Codeup.

In the connected build, click a branch in OpenIDEA's Git branches
popup to open its actions and choose **Codeup: New merge request**. The plugin checks that the
selection belongs to the current repository and looks up the exact source
branch on Codeup. For a local branch, push it under the same name first.
For a remote branch, select the remote that points to the linked repository.
Select a single repository when the IDE groups branches across roots.

This opens a separate draft per source branch. Repeating the action returns
to that draft and preserves edits. If the source is the default branch,
choose a different target manually. The action does not check out, push or
submit a branch.

From the list toolbar, choose **New merge request** to open a form in the
editor area. Open either branch menu and type to search Codeup. A check marks
the current choice and a badge identifies the default branch. Scroll for more
results. Click a branch or use the arrow keys and Enter. Press Escape or click
outside the menu to keep the current choice. Inspect the latest commits and switch
between the form, dated commit rows, and the embedded changes tree
with inline Diff. Select a file to preview it or double-click to open it
in the editor. Counts above 99 show **99+**. Hover over
the badge for the full count. Click the short SHA to reveal the full value
or use the copy icon with the optional clipboard permission.
Click a commit title or double-click its row to inspect the first-parent Diff in this tab. **Open in Codeup**
is available separately. Returning to the list preserves expanded messages.
Use **Confirm** to submit. Enter in the title field leaves the form open.

In a trusted local project, allow the optional **process:git** permission
to check for conflicts automatically. The plugin compares the selected Codeup
commit IDs using `git merge-tree --write-tree`. Missing commits are
fetched once by ID from a matching Codeup remote using Git's own credentials.
This can add Git objects but leaves the checkout, index, refs and FETCH_HEAD
alone. Conflicts and unavailable checks appear beside the title. Neither
prevents creation. A clean local check cannot guarantee server mergeability.

The commit list and paged pickers load more as you scroll. If a request
fails, choose **Retry** to continue from the same place. The tree uses
the paths returned by the branch comparison. The plugin loads the
selected file on demand and verifies both sides against Codeup's object
IDs. Changing branches replaces the preview. The form checks up to five pages of open requests for an exact same-repository source and target match. **Open existing MR** keeps the draft in its tab. An incomplete scan is flagged and the server still checks for conflicts at submission.

![Existing request for the selected branches](screenshots/codeup-duplicate.png)

Enter a title and optionally
add a Markdown description, reviewers, repository labels, and work items
from the same Yunxiao organization.

- Choose **Description templates** to append one of five built-in Markdown
  templates or a repository template from the default branch. Built-in
  templates use Chinese regardless of the IDE language. Choose **Add commit
  notes** on the toolbar to insert notes from the branch comparison. The form waits
  for the selected template or commit notes before enabling submission. Local Markdown preview
  hides the templates’ instructional comments without removing them from the draft.
- Click **+** beside **Reviewers** to see suggested repository members or type a name to search the organization.
  Choose **Add** to append the checked people. Existing reviewers stay on the request.
  In a draft, remove reviewers using their chips. The shortcuts beside **+** immediately
  add reviewers from your recent merge requests in this repository.
- Choose **Edit reviewers** on the creation form or an existing MR to change the
  whole selection. An empty query lists repository members. Type to search
  the organization. Select or deselect all loaded matches without losing
  checked members outside the search. Use ↑, ↓, Page Up or Page Down to
  browse results while typing and Enter to toggle the highlighted row. Confirm
  to apply the selection or cancel to keep the previous list.
- Confirm checked labels to apply them to the draft. **New** and **Manage**
  edit shared repository labels. Saving in the label editor takes effect
  immediately, even if you later cancel the merge request. Codeup keeps
  the previous description when an [update](https://help.aliyun.com/zh/yunxiao/developer-reference/updateprojectlabel)
  provides an empty description.
- Focus the resource field to see work items assigned to you or created by you.
  The first accessible Projex project is selected initially. Use **Switch project**
  to search a different project. Search by title or enter a work item URL or ID.
  [Work item search](https://help.aliyun.com/zh/yunxiao/developer-reference/searchworkitems)
  requires Projex read access and covers one project at a time. Dismissing
  the picker clears the search and keeps previously selected work items.

**Work in progress** adds the [WIP title prefix](https://help.aliyun.com/zh/yunxiao/user-guide/consolidation-request-capability-overview/).
Toggle the checkbox, edit the prefix, or use **Mark as WIP** and **Remove WIP** in the title field.
The prefix counts toward the 256-character limit.

Optional AI review runs in Yunxiao and requires the organization's AI review
feature. The plugin checks the [central service defaults](https://help.aliyun.com/zh/yunxiao/user-guide/ai-intelligent-code-review)
against the branch comparison. More than 200 files, 20,000 added and deleted
lines combined, or 1,000 commits disables AI review. Hover over or focus the
option for details. If some line counts are unavailable, the known subtotal is
a lower bound. The service may enforce different limits. You can still create
the request without AI review.

The new request opens in its own editor tab and appears in **Created by me**.
If attaching labels fails, the creation tab shows the new MR number and lets
you retry the labels on that MR.
[CreateChangeRequest](https://help.aliyun.com/zh/yunxiao/developer-reference/createchangerequest-create-merge-request)
· [SearchMembers](https://help.aliyun.com/zh/yunxiao/developer-reference/searchmembers-search-for-a-list-of-organization-members)
· [GetCompare](https://help.aliyun.com/zh/yunxiao/developer-reference/getcompare)

## Open the overview

Click a request or press Enter to open an editor tab for that request.
The list and filters remain in the tool window. Selecting the same request
focuses its existing tab. The back arrow closes the tab.
**Overview** shows the branches, merge conditions, file tree, description,
versions, discussion and reviewers. Select a file here to switch to **Files**
in the same request tab. The plugin expands the path and previews the selected file.

After a plugin reload, inactive MR tabs resume when selected so that the visible tab and inbox can load first. The overview, changed files and commit history load separately. If Codeup
rejects a large comparison (HTTP 413), the affected section offers **Retry**
and **Open in Codeup**. You can still read the overview and discussions.
File counts and line totals stay hidden until the comparison succeeds.
Choose a version in the activity list to compare it with the latest patch
on the other side.
**Base** on the default comparison represents the latest target patch
paired with the latest source. Hover for its version and commit ID.

Drag the file tree divider or use its arrow keys to resize it. Double-click
to reset the width. Use the two panel icons to show or hide either side.
Filter activity by event type, resolved or unresolved threads, current source
version or current file. To filter by file, select one in **Files** and return
to **Overview**. **Current version** includes threads mapped to that version.
**Originally on this version** uses the original comment patch. Use the
line link on a mapped comment to open the corresponding Diff. Long text
can be expanded. **Show more activity** displays another 40 entries.
Returning to the overview can reuse discussion data for 30 seconds.
Refresh to fetch it again.

Hover over a reaction to see the participants returned by Codeup. The timeline uses the MR creation date, dated reviewer decisions,
patch versions, and each comment's most recent edit and resolution change.
Select a comment reference to return to the thread. **Key activity** hides
the initial target baseline and separate comment edit and resolution events.
Threads and subsequent target updates stay visible. **All activity** remains
the default.

Merged and closed requests show their current outcome below the dated events.
Select the short merge SHA to see the full value or use its copy button.
The last update time belongs to the entire MR and can change after merge or
closure. The OpenAPI records do not supply a complete history of earlier
titles, descriptions or reviewer assignments.

Descriptions and Markdown comments, replies and drafts share one renderer.
For Codeup rich-text comments, the plugin reads the text and line breaks from
JsonML and ignores the supplied HTML. Editing and saving a changed rich-text
comment replaces its original formatting with Markdown. Resolving or reopening
a discussion preserves its original content. The native Diff and discussion
list show plain text, including the labels of Markdown links.
The description, review and comment editors share formatting and preview
controls with the creation tab. Editing preserves the Markdown source.
Preview escapes HTML and does not load external images or follow links.
Unsent comments are kept separately for each destination patch while this
tab stays open. **Save draft** stores a comment in Codeup. Expand **My draft
comments** to see your saved drafts, including inline drafts. For open
requests, the **Drafts** count in the header opens the same list from
Overview or Files. You can edit
or delete your own comments and replies in the activity feed. The version beside **Publish comment** identifies the patch.

## Compare versions and commits

- Use the version selectors in **Overview** or **Files** to compare patches.
  Both menus stay on the current tab and list versions in descending order
  with creation times. The left side offers Base or an earlier source version.
  The right side offers newer source versions, or all source versions for Base.
  A target-to-source review uses the MR change tree. Comparing two source
  versions uses their commit IDs directly.
- **Commits** lists the changes from the latest target to the latest source.
  Its count comes from that comparison, even after merge. The arrows in the
  header show how far the branches are currently ahead or behind.
  Click a commit title or double-click its row to compare it with its first parent.
  Back returns to the commit list. **Files** keeps the
  previous patch comparison. Commits without a parent show an explanation.
- In **Files**, use the native tree to browse a comparison. Choose a file in
  **Overview** to open **Files** with that file selected.

## Review files in the MR tab

Search paths in the overview tree and filter by change type, read state
or unresolved discussions. Check a file to mark it read locally. Changing
its contents invalidates that mark. If blob IDs are missing, the mark only
applies to the same comparison. The plugin remembers the selected file per
MR and the tree width, panel visibility and filters per account and repository.

The Diff toolbar shows your position in the comparison and the read count.
**Mark read and next** waits for the mark to save, then opens the next
matching file. With **Unread** selected, navigation continues from the
file you just marked even after it disappears from the tree.

**Remember this review version** saves a local comparison point. Submitting
a review also records it. When a newer source version appears, **Since review**
compares the two versions. Use the file row to copy its path or the **More**
menu to copy the MR link or either branch name.

- **Alt+Up/Down** moves between files in the filtered list.
- **Alt+Shift+Up/Down** moves between unresolved threads.
- **Ctrl+Enter** or **Cmd+Enter** submits from the comment text area.

The creation and detail tabs embed OpenIDEA's native tree and read-only Diff.
Group files by directory or switch to a flat list. Double-click a file to open
its Diff in a separate editor.

On the latest comparison of an open MR, preview a file in **Files** and
choose **Add line comment** on the tree toolbar. In the editor below the Diff,
type a line number, choose
the left or right snippet, then publish or save a draft. For direct gutter
comments and replies, double-click the file to use the separate Diff editor.

The Codeup tool window keeps the inbox and its filters visible. Both MR tabs
reserve space for counts while comparisons load. Refreshing the same version
keeps the current file tree and totals visible. Wait for the refreshed tree
before selecting a file. Changing the comparison clears the previous files.

For a connected, open MR on its latest target and source versions, select a
line in the separate Diff editor to publish a comment. You can also reply,
resolve or reopen a discussion. These actions write to Codeup immediately.
For a private draft, choose **Line comment / draft** in **Files**. Choose
**Back to native review** to return to the tree.

The offline sample, new MR comparisons, older versions and individual commits
stay read-only in the native Diff. Reopen the Diff after changing revisions
or reopening the originating tab.

## Discuss a change

Each MR editor tab shows its unresolved comment count. Hover over a **99+**
badge for the exact count. The badge updates with the MR details and discussion
actions. The badge stays hidden when the count is zero or unavailable.

Returning to the inbox or a visible MR tab checks for remote changes.
With **events**, development builds also check the visible inbox and MR
when you switch back from another IDE window, even if focus lands outside
the Codeup panel. Focus and visibility events within 15 seconds of a check
are coalesced. This works
independently of five-minute polling. In Overview, Commits and Checks on the
latest comparison, the plugin checks MR metadata before reloading. It skips
automatic reloads during edits, while drafts or menus are open, and when
reading diffs, discussions or older comparisons. Use **Refresh** for an
immediate update. Separate project windows do not receive live push updates.

- The discussion menu groups published threads by file. Choose **All comments**
  or **Unresolved** and use the arrows to step through one thread at a time.
  Choose the filter again to restore the full list. Open a thread
  to preview the matching file Diff. The original line number stays on the row.
  Choose **Go to comment line** to open an IDE Diff at the matching
  line on its original side. Double-click a mapped thread or press Enter or F4
  to open the same location. Type to find visible threads and use ← and →
  to navigate groups.
  When Codeup locates an earlier thread on the selected patch, navigation uses
  its mapped path and line. Replies retain the original anchor. Outdated
  threads are marked in the activity feed. Global discussions, ambiguous
  paths and unmapped older threads remain visible without a Diff link. Use **Read full discussion** to include replies.
- In **Line comment / draft**, click a line number on the left or right.
  Write and preview Markdown below the Diff, then publish or save a draft.
  Returning to the same line and side in the same tab restores unsent text.
  **Cancel** discards that text. New line comments and drafts require an open
  request and the latest base-to-source comparison. If the comparison changes
  before you submit, refresh and check the line again.
- In **All comments** or **Unresolved comments**, select a thread to reply or
  resolve it. Replies, resolutions and reopens keep the same thread selected
  while it remains visible. Resolving a thread in **Unresolved comments**
  selects the next remaining thread, or the previous one at the end.
  If the change succeeds but the discussion cannot reload, **Retry**
  refreshes the discussion without repeating the change.
  You can reopen a resolved discussion in **All comments**. The plugin uses the thread's original patch and line for replies.

## Review and merge

- Select **Approve** to approve a request or open its dropdown to request changes. Either vote can
  include a review message. Drafts start unchecked and stay private unless
  selected. Check the count on the submit button before confirming.
  Submission waits for the draft list. If loading fails, retry or choose
  **Continue without drafts**. The plugin offers review to assigned reviewers
  and on requests with an explicitly empty reviewer list. Codeup checks
  the account's permissions.
- **Merge** requires an open request outside WIP, no conflicts and passing
  merge requirements. Choose a merge method and confirm the branches.
  The remote source branch is kept by default. Choose **Delete remote source
  branch after merge** to ask Codeup to remove it as part of the merge.
  On a merged MR, **More actions → Delete remote source branch** removes it
  separately. Both paths require confirmation and a matching tip in the
  current repository. Default and protected branches are excluded. Local
  branches are untouched. Both review and merge recheck the latest patch
  IDs and commit hashes before submitting. These checks cannot prevent changes
  between the last read and the write.
- Use **More actions** to toggle WIP or close an open request, reopen a closed
  request, or download a comparison. Choose a Patch or Diff archive in the download dialog.

## Resolve conflicts locally

For a conflicting request, select **Resolve in OpenIDEA** on the latest
comparison. Open a single trusted Git repository with a matching Codeup
remote. Both branches must belong to that repository. Allow the optional
`process:git`, `editor.read` and `ide.commands` permissions for this action.
The plugin checks the invoking window for unsaved editors and requires a
clean checkout, including the index and untracked files.

- Check the branch names and commit IDs in the confirmation. Codeup's target
  patch can be older than the remote target branch. The plugin checks both
  remote tips again after confirmation and fetches missing objects.
- Git switches to the source branch, creating it at the reviewed commit if
  needed. An existing branch at another commit blocks the operation.
  Git merges the remote target into the source without committing.
- In the native **Conflicts** dialog choose a file and **Merge…**. Repeating
  the action reopens matching unresolved conflicts. Commit and push the
  source branch yourself, then return to the MR tab to refresh. To cancel
  the local merge, use **Abort Merge** in Git. Closing the dialog leaves the
  merge in progress. Aborting leaves the source branch checked out.

## Manage the request

You can edit the title and description in **Overview**, update reviewers,
attach labels, and manage work item links on open, merged, and closed requests.
Codeup and Projex check your permissions when you save. Editing these details
does not reopen the request.

- Edit the title or Markdown description in place. Choose **Save** or press
  Command/Ctrl+Enter to submit. Press Escape to cancel.
- Search and select reviewers and subscribers beside their edit buttons.
  Confirm the selection to apply changes. Closing the picker discards them.
- When Codeup returns a subscriber list, use **Subscribe**, **Unsubscribe**
  or **Edit subscribers** in the sidebar. Refresh if someone else has changed
  the list. Reviewer comments are separate from approval and rejection.
  The merged outcome shows revert status and links to Codeup for supported
  revert or cherry-pick operations when the API provides those flags.
- Use **+** beside **Reviewers** in the sidebar to add people. Choose **Add** to save
  the additions directly, or press Escape to cancel. Use **Edit reviewers** to remove people.
- Confirm the selected labels once in the sidebar picker to attach them. Attached labels
  appear checked and locked. Hover over a label to see its description.
  Use **Remove in Codeup** to open the MR and remove labels there.
- Use **+** and select a work item to check its relationship to this MR.
  Check the selected item in the picker and confirm to link or unlink it. Removing a link keeps the
  work item. The plugin remembers IDs from creation, linking and confirmed
  lookups on this device. It checks Projex before displaying the items, three
  at a time. Use **Check more links** for the next group or **View in Codeup**
  for the full list, including links added elsewhere.
- For description generation or AI review on an existing request, choose
  **More actions → Open in Codeup** and continue on the web.
- After OpenIDEA reclaims an idle plugin, the next interaction restores the
  current filters and fetches the first page again. Open MR tabs reconnect
  when revisited. Recovery checks the project, window, account, and repository.
  If they changed, open the request from the current inbox. A write interrupted
  by session loss needs your confirmation again.

## Inspect automated checks

**Automated checks** shows the current MR requirements and
conflict status. The selected source patch supplies the CI results, including
required checks, duration, counts and quality thresholds when available.
Expand a check to inspect its details. The list includes check runs, the
triggering user and invalidated checks when supplied by Codeup. **Build
details** opens an HTTPS link in the browser after confirmation.
Completed results can be reused for two minutes. While this tab and its
checks page are visible, running checks refresh about every 15 seconds.
A failed optional check does not imply a blocked merge. The browser action
opens the selected request on codeup.aliyun.com in the live build.

## Data and limits

The signed-in account needs permission for each action. The plugin writes to
Codeup or Projex only on explicit user action. If the result is uncertain,
check the request in Codeup before retrying. The review pane shows read-only
snapshots. Local conflict resolution can change your checkout.

Reopening an unchanged request within 60 seconds can reuse its details and
versions. The plugin keeps up to eight such snapshots in memory. Refresh the
request to fetch both again. Write preconditions use live data.

The plugin also keeps up to 32 verified text blobs (4 MiB total) in memory.
Comparisons can reuse a file across versions or renames when its full object
ID matches. Both caches separate accounts, organizations and repositories.
Version keys still include both repository IDs, MR ID, patch sets, commits,
paths and blob IDs.

The plugin checks file object IDs against the MR change tree or commit comparison.
The comparison API requires the repository to resolve both commits. Large
comparisons can hit the service or host response limit. The plugin reports
request errors and does not replace missing versions with branch tips.
When a target patch lacks the reviewed file or its blob differs, the plugin
queries the selected commits with `straight=false`. It caches the comparison's
boundary parents for that patch pair and tries up to four distinct candidates
per file. Only a blob matching the change tree's old object ID can be shown.
The Diff labels the old side with this object ID. Direct patch comparisons
and individual commits always use the exact requested revisions.
If no verified snapshot is available, open the file in Codeup. Binary content, files over
1 MiB per side, invalid text, partial trees and missing permissions are
reported explicitly. The preview does not embed comment threads in the Diff.
Cross-repository access depends on having read access to both sides.

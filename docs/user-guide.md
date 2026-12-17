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

Open Tools → Codeup: Merge Requests. Leave **Repository** empty to detect
the current project's HTTPS or SSH remote on codeup.aliyun.com, preferring
`origin`. An explicit repository ID or full Codeup namespace/path overrides
detection in every project where that setting applies. Without a matching
remote or override, the panel shows an unlinked-project notice and a
**Refresh** button. It never lists merge requests across the organization.

**Refresh** reads the settings and remotes again. It keeps filters for the
same account, organization and repository. Switching scope restores the saved
status for that scope and starts a separate draft session for new requests.

Multi-request operations such as loading the inbox and comparing revisions
use OpenIDEA's 60-second background task budget. Each Codeup HTTP request
still has a 10-second limit. A timeout never triggers an automatic write retry.

## Find a merge request

The first visit starts on **Created by me** with **Open** selected. Use the menu
in the top left to switch to **Needs my review** or **All merge requests**.
Codeup remembers the last scope for the project. The plugin uses local
storage to remember the last status per account, organization, repository
and scope. **Needs my review** always shows open requests.

The inbox highlights the visible MR when you switch or close editor tabs.
Filtering out that request hides the highlight until the row returns.
Reopening a request restores its row if it matches the current filters.
When multiple MR tabs are visible in split panes, the most recently shown one is highlighted.

During a session each scope keeps its own filters and title search.
Refresh, create and search appear in the
tool window header or below the menu in narrow panes. Reset is available
in the toolbar when applicable. Select a status to switch directly
between open, merged, closed and all requests.

The row below the statuses
has author, reviewer, type, target branch
and repository label filters. Select one target branch or choose **All**
to clear it. Authors, reviewers and labels support multiple selections.
Confirm to apply the checked entries, or confirm an empty selection to
clear the filter. Member search filters loaded names and accounts
immediately and searches the organization after a short pause. Results
are combined by user ID. Checked entries survive changes to the search.
The label picker also offers **New** and **Manage** for live repositories.
**Reset** returns to open requests in the same scope and clears the title search.

Open **Search** and press Enter or click **Search** to submit. Time spent
typing does not count against the request timeout. Escape cancels the search.
Submit an empty field to clear the title filter.

To open a request directly, enter `!42`, `#42`, a Codeup URL ending in
`/change/42`, or `id:` followed by the MR business ID in Search. The target
must match the current repository. This keeps the list filters in place.

**Created by me** fixes the author. **Needs my review** shows only open
requests assigned to you that you have not reviewed. Only open requests
have a type filter. Choose **All** to clear just the type filter, or
select **Draft (WIP)** or **In review**. Confirm to apply, or press Escape to cancel. Selecting both types or neither also shows **All**.
Choosing another state clears the types.

Counts above 99 appear as **99+**. Filters evaluated locally show the
selected count once all pages have been checked. Label filtering may need
individual label lookups for matching requests.
Scroll near the end to load the next page.

Each row shows the MR state, review votes and comment counts. If a list
response omits state, the plugin uses a merge revision or matching repository
and MR IDs in filtered results. Unconfirmed states are shown as unknown.

## Create a merge request

From the list toolbar, choose **New merge request** to open a form in the
editor area. Choose remote branches, inspect their latest commits, and switch
between the form, dated commit rows, and the embedded changes tree
with inline Diff. Select a file to preview it or double-click to open it
in the editor. Counts above 99 show **99+**. Hover over
the badge for the full count. Click the short SHA to reveal the full value
or use the copy icon with the optional clipboard permission.
Select a commit to inspect its first-parent Diff in this tab. **Open in Codeup**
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
IDs. Changing branches replaces the preview. Enter a title and optionally
add a Markdown description, reviewers, repository labels, and work items
from the same Yunxiao organization.

- The description cards and **More templates** append one of five built-in
  templates for standard changes, detailed reviews, bugs, features or improvements.
  The plugin keeps their Markdown in Chinese regardless of the IDE language.
  **Description templates** also lists repository templates from the default branch.
  Both menus offer commit notes from the branch comparison. Local Markdown preview
  hides the templates’ instructional comments without removing them from the draft.
- Click **+** to see repository members or type a name to search the organization.
  Confirm to apply checked reviewers. The shortcuts beside **+** immediately
  add reviewers from your recent merge requests in this repository.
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
Choose a version in the activity list to compare it with the latest patch
on the other side.
**Base** on the default comparison represents the latest target patch
paired with the latest source. Hover for its version and commit ID.

Drag the file tree divider or use its arrow keys to resize it. Double-click
to reset the width. Use the two panel icons to show or hide either side.
Filter activity by version, request and review actions, comments or unresolved
threads. The timeline uses the MR creation date, dated reviewer decisions,
patch versions, and each comment's most recent edit and resolution change.
Select a comment reference to return to the thread. Codeup's current records
do not provide a complete audit history.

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
comments** to see your saved drafts, including inline drafts. You can edit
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
  Select a commit to inspect it against its first parent. Back returns to the commit list. **Files** keeps the
  previous patch comparison. Commits without a parent show an explanation.
- **Files** shows a read-only unified or side-by-side Diff. Use the arrows
  for previous and next changes. Double-click a file or use **Open in IDE Diff**
  to inspect the same snapshots in an OpenIDEA editor.
  Switching to Overview and back keeps the current file and scroll position.
  Choosing a file in Overview explicitly navigates to it instead.

## Use the native review tool window

In **Files** on a draft or an existing MR, choose **Native review** to show the
current comparison in the Codeup tool window. Group files by directory or switch
to a flat list, preview a change and open its Diff. The back arrow returns to the inbox.

For a connected, open MR on its latest target and source versions, select one
line on either side to publish a comment. You can also reply, resolve or reopen
a discussion. These actions write to Codeup immediately. To save a draft, use the
inline viewer in the MR tab. The offline sample, draft MRs, older comparisons
and individual commits stay read-only in the native Diff. Reopen the Diff after
refreshing or closing the originating MR tab.

After changing versions or branches, choose **Native review** again to review the
new comparison. Closing the source tab clears its native review.

## Discuss a change

Each MR editor tab shows its unresolved comment count. Hover over a **99+**
badge for the exact count. The badge updates with the MR details and discussion
actions. Refresh the MR to see changes from other reviewers. The badge stays
hidden when the count is zero or unavailable.

- The discussion menu groups published threads by file. Choose **All comments**
  or **Unresolved** and use the arrows to step through one thread at a time.
  Choose the filter again to restore the full list. Open a thread
  to preview the matching file Diff. The original line number stays on the row.
  Choose **Go to comment line** to open a read-only IDE Diff at the matching
  line on its original side. Use **Open in IDE Diff** to work with native discussion threads.
  Global discussions, ambiguous paths and comments known to belong to other
  patches stay visible without a Diff link. Use **Read full discussion** to include replies.
- Click a line number on the left or right in the embedded Diff. Choose to publish or save a draft, then enter a comment on that
  line of the selected patch. The action is available in target-to-source reviews.
- In **All comments** or **Unresolved comments**, select a thread to reply or
  resolve it. You can reopen a resolved discussion in **All comments**. The plugin uses the thread's original patch and line for replies.

## Review and merge

- Select **Approve** to approve a request or open its dropdown to request changes. Either vote can
  include a review message. Check the drafts to publish with that review. Unchecked drafts stay private. The plugin offers review to assigned reviewers
  and on requests with an explicitly empty reviewer list. Codeup checks
  the account's permissions.
- **Merge** requires an open request outside WIP, no conflicts and passing
  merge requirements. Choose a merge method and confirm the branches.
  The source branch is kept. Both review and merge recheck the latest patch
  IDs and commit hashes before submitting. These checks cannot prevent changes
  between the last read and the write.
- Edit the title or description from **Overview**. Use **More actions** to
  toggle WIP, close or reopen the request, or download it. The download dialog
  shows Git commands and links to patch and Diff archives.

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

- Use the sidebar to update reviewers or attach labels. Attached labels
  appear checked and locked. Hover over a label to see its description.
  Use **Remove in Codeup** to open the MR and remove labels there.
- Use **+** and select a work item to check its relationship to this MR.
  Confirm to link it or remove the existing link. Removing a link keeps the
  work item. The plugin remembers IDs from creation, linking and confirmed
  lookups on this device. It checks Projex before displaying the items, three
  at a time. Use **Check more links** for the next group or **View in Codeup**
  for the full list, including links added elsewhere.
  Description generation and AI review also open the request in Codeup,
  where you can start the corresponding action.
- After a plugin reload, select the request in the inbox again if prompted.
  This reconnects the existing tab and loads its details.

## Inspect automated checks

**Automated checks** shows the current MR requirements and
conflict status. The selected source patch supplies the CI results, including
required checks, duration, counts and quality thresholds when available.
Expand a check to inspect its details.
A failed optional check does not imply a blocked merge. The browser action
opens the selected request on codeup.aliyun.com in the live build.

## Data and limits

The signed-in account needs permission for each action. The plugin writes to
Codeup or Projex only on explicit user action. If the result is uncertain,
check the request in Codeup before retrying. The review pane shows read-only snapshots. Local conflict resolution can change your checkout. A mounted view caches only
the last decoded comparison. Changing the version replaces that cache.
Version keys include both repository IDs, MR ID, patch sets, commits, paths
and blob IDs.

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

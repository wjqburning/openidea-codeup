# Permissions and data

The [plugin manifest](../plugin/plugin.toml) requests the capabilities below.

## Required permissions

| Capability | Why the plugin requests it |
| --- | --- |
| `project.read` | Read the open project's context to associate the request with a local checkout. This grant permits reading project files. |
| `vcs.read` | Read Git repository information, identify the Codeup remote and get the branch selected in the Git menu. |
| `storage` | Remember the public OAuth client ID and renewal time, list status, local creation forms (including text and selections), reading progress, layout, filters and the IDs of known work items per account, organization, repository and MR. |
| `secrets` | Store personal, access and refresh tokens using OpenIDEA Secrets. Only the host injects the saved refresh token into the Yunxiao token request. |
| `net:openapi-rdc.aliyuncs.com` | Load repository, member, MR, file and check data. Send requested changes to Codeup and Projex. |

[Browser sign-in](user-guide.md#connect-to-codeup) takes priority over a personal
token. Review the Yunxiao grant before accepting it. For a read-only trial,
use a personal token limited to the reads you need. The plugin sends review
comments, descriptions and other edits when you submit them. **Save draft**
also sends the comment to Codeup, where it stays private until you publish
it separately or include it in a review. Unlinking a work item removes its association with
the current MR in Projex. Saving a shared
label updates the repository even if you later cancel MR creation.

Changing subscribers updates the MR in Codeup. Deleting a remote source
branch affects everyone using the repository. The plugin asks for confirmation
and uses the same Codeup API grant for this operation. The optional local Git
permission is not required. Opening an HTTPS check link after confirmation
uses the system browser without forwarding plugin credentials.

## MCP clients

Enabling the IDE's MCP server makes review data available to connected
clients, including source changes, discussions and your private drafts.
Use a trusted client, keep authentication enabled and listen on loopback.
The plugin uses the same Yunxiao account and repository access as the IDE.

Of the 39 tools, 17 query data. Two can act directly. `mr_open` navigates
in the IDE and `mr_draft_create` saves a private comment on Codeup.
The other 20 require confirmation in the IDE. Check the repository, MR,
branches and proposed changes before approving. Cancel to send no change.
Publishing selected drafts can make them visible without a review vote.
Unselected drafts remain private. A merge keeps the source branch.

After approving a request, check `mr_write_status` and verify the result
before retrying a failed or interrupted operation. See the
[agent workflow](user-guide.md#request-changes-from-an-ai-agent).

## Optional capabilities

Grant only what the workflow needs. OpenIDEA grants capabilities to the plugin
beyond the single action that triggered the prompt.

| Capability | Plugin use | Scope of the grant |
| --- | --- | --- |
| `events` | Follow the focused file across repositories, check visible reviews on IDE window focus, refresh on Git or plugin settings changes and release closed project state. Without it, use manual refresh. | Lets the plugin subscribe to IDE events, including project paths. |
| `url.handle:codeup.aliyun.com` | Open matching MR links in the IDE. Decline to keep normal link handling. | OpenIDEA derives this grant from the URL handler. The plugin receives clicked content URLs on that host, including paths and query strings. It strips query strings and fragments before resolving an MR. |
| `clipboard` | Copy a commit link, commit SHA, MR link, branch name or changed file path. | Web views can read and write the clipboard. |
| `process:git` | Check conflicts, fetch missing objects and, with confirmation, create a detached review worktree or start a local merge. | **High risk.** Running Git can execute code on your machine. The grant covers more than these specific commands. |
| `editor.read` | Match unresolved discussions to local source lines, identify the current file in a multi-repository project and check for unsaved changes before switching branches. | Can also expose editor contents and selection. |
| `ide.commands` | Refresh Git status and open the native conflict dialog. | **High risk.** Can invoke other IDE commands, including ones that run programs or change Git state. |

### Checking and resolving are separate operations

**Automatic check.** With Git access, the creation form runs
`git merge-tree --write-tree`. If a commit is missing, Git can fetch it by ID
from the matching remote using your Git credentials. This adds objects without
switching branches or changing the index, refs or `FETCH_HEAD`.

**Local resolution.** With all three Git, editor and command grants, the plugin
checks for a clean checkout and asks you to verify the branches and revisions.
Confirming can create or check out the source branch and merge the remote
target into it. The plugin does not commit or push. Closing the dialog leaves
the merge in progress. See [resolve conflicts locally](user-guide.md#resolve-conflicts-locally)
for how to finish or abort.

**Remote merge.** The MR's **Merge** action changes Codeup after confirmation.
It is separate from local conflict resolution. If a write times out, inspect
Codeup before retrying.

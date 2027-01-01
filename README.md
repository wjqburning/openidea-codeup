# Codeup for OpenIDEA

[简体中文](README.zh-CN.md) · [Features](#features) · [Download 0.7.0 Beta](https://github.com/wjqburning/openidea-codeup/releases/download/v0.7.0/wjqburning.codeup-0.7.0-beta.zip) · [Installation](docs/installation.md#install-the-signed-beta) · [User guide](docs/user-guide.md) · [Screenshots](docs/screenshots/README.md)

Create, review and merge Alibaba Cloud Yunxiao Codeup merge requests (MRs) in OpenIDEA. Keep the filtered list open in the sidebar while you compare revisions, read discussions and check CI results in a separate tab for each MR.

![Sample MR open in OpenIDEA with the inbox, file tree and native Diff side by side](docs/screenshots/native-review.png)

## Install and open your first MR

**Codeup 0.7.0 Beta** requires [OpenIDEA 0.1.64](https://github.com/l0ng-ai/openidea/releases/tag/v0.1.64) or later with plugin API 1.27.

**Upgrading from 0.6.0?** Update in place to keep your sign-in and permission choices. All 39 MCP tool names are unchanged. On OpenIDEA 0.1.63, stay on [0.6.0 Beta](https://github.com/wjqburning/openidea-codeup/releases/tag/v0.6.0).

1. In **Settings → Plugins → Marketplace**, search for **Codeup** by **wjqburning**. Choose **Install** or **Update** for version 0.7.0. If the marketplace still shows 0.6.0, download the [signed Beta ZIP](https://github.com/wjqburning/openidea-codeup/releases/download/v0.7.0/wjqburning.codeup-0.7.0-beta.zip) and follow the [verification and installation steps](docs/installation.md#install-the-signed-beta). The ZIP includes the local catalog, plugin and screenshots.
2. Open a project with a Codeup Git remote. In the **Codeup** tool window, choose **Sign in to Yunxiao** and review the grant in your browser. One sign-in covers all repositories in this installation.
3. Select a request or use **Search Codeup** to look up a title, MR number or link. Click a file to preview it in the MR tab. Double-click to open a separate Diff editor with discussions.

If no repository appears, check that the project has a Git remote on `codeup.aliyun.com`, then choose **Refresh**. You can also [clone a repository](docs/user-guide.md#clone-a-codeup-repository) from OpenIDEA.

**Upgrading from 0.5.0?** Update in place to keep your sign-in and local data. Permissions are unchanged. All six previously released MCP tools have new names, with no aliases. Refresh your client and update saved prompts, scripts and allowlists using the [migration table](CHANGELOG.md#mcp-tool-names). For example, use `wjqburning_codeup__mr_get` in place of `wjqburning_codeup__get_mr`.

## Features

| Feature | Available in 0.7.0 Beta |
| --- | --- |
| [Sign-in](docs/user-guide.md#connect-to-codeup) | Sign in through your browser with automatic OAuth renewal or use a personal token. Repositories share a sign-in. The Local build stores OAuth credentials separately. |
| [Repositories](docs/user-guide.md#clone-a-codeup-repository) | Detect Codeup repositories from Git remotes. Browse by organization and clone over SSH or HTTPS. |
| [Multi-repository workspaces](docs/user-guide.md#multiple-repositories) | Switch checkouts without losing filters, selection or drafts. Follow the active file with `events` and `editor.read`. |
| [MR inbox](docs/user-guide.md#find-a-merge-request) | Switch between **Created by me**, **Needs my review** and **All merge requests**. See status counts, branches, conflicts and unresolved discussions. |
| [Search and filters](docs/user-guide.md#recent-searches-and-current-branch) | Look up titles, numbers or links. Filter by status, author, reviewer, type, target branch, label or creation date. Reuse the last ten searches and filter combinations. |
| [IDE shortcuts](docs/user-guide.md#ide-shortcuts) | Press **Shift** twice to find loaded MRs. Use **Alt+Enter** in the inbox to open one to the right. Find the current branch’s MR from Git or enable Codeup link handling. Links ending in `/change/42/diffs` open **Files** directly. |
| [Read status and reminders](docs/user-guide.md#reading-status-and-reminders) | Mark requests read or unread and see pending reviews in the status bar. Five-minute checks for the visible inbox and review notifications are separate options, both off by default. With `events`, returning to an IDE window checks its visible inbox and MR. |
| [MR creation](docs/user-guide.md#create-a-merge-request) | Start from the inbox or a published branch. Check for duplicates, compare branches and commits, save a local draft, set WIP and preview Markdown. Use templates, commit notes or Yunxiao AI review where enabled. |
| [Members and links](docs/user-guide.md#manage-the-request) | Search and select reviewers or subscribers in bulk. See your own account and tell members with the same name apart. Manage labels and link or unlink Projex work items. |
| [Overview and activity](docs/user-guide.md#open-the-overview) | Inspect merge requirements, patch versions, review decisions and discussions. Filter activity by event, version, file or resolution status. |
| [Versions and commits](docs/user-guide.md#compare-versions-and-commits) | Use the native tree and Diff to compare against Base or between source versions. Double-click a commit to compare it with its first parent, or compare two available commits in local Git. |
| [File review](docs/user-guide.md#review-files-in-the-mr-tab) | Search paths and filter by change type, read state or unresolved discussions. Mark a file read and move to the next. Save a review point to see what changed since then. |
| [Discussions](docs/user-guide.md#discuss-a-change) | Post general or inline comments, save private drafts, reply, resolve or reopen threads. Double-click a file to open a separate Diff and navigate to a discussion. |
| [Editor markers](docs/user-guide.md#editor-discussions) | With `events` and `editor.read`, check up to eight unchanged open files together. Each file shows its unresolved count and a shortcut to the first discussion in the Diff. |
| [Review decisions](docs/user-guide.md#review-and-merge) | Approve or request changes, add a review message and select which draft comments to publish. |
| [Automated checks](docs/user-guide.md#inspect-automated-checks) | Inspect required checks, durations, quality thresholds and build links. Running checks refresh about every 15 seconds while the checks tab is visible. |
| [MR management](docs/user-guide.md#manage-the-request) | Edit titles, descriptions and reviewers on open, merged or closed MRs with the appropriate permissions. Toggle WIP, close or reopen a request. |
| [Merge and cleanup](docs/user-guide.md#review-and-merge) | Check merge requirements and choose a merge method. Keep the remote source branch by default or confirm deletion of an eligible branch. |
| [Separate worktree](docs/user-guide.md#review-in-a-separate-git-worktree) | With `process:git`, check out a source revision from a same-repository MR in a new window without changing the active checkout. |
| [Local conflicts](docs/user-guide.md#resolve-conflicts-locally) | Grant the relevant permissions to check conflicts and confirm before starting local resolution in OpenIDEA. Commit and push manually. |
| [AI agents and MCP](docs/user-guide.md#read-codeup-from-an-ai-agent) | 39 tools, including 17 queries for MR data, discussions, changes since review, activity snapshots and work item links. Open an MR or save a private draft directly. The remaining 20 actions require IDE confirmation, including publishing selected drafts, reviewing, creating and editing requests, toggling WIP, managing reviewers, subscribers, labels and work item links, and merging. |

**Where drafts are saved.** A new MR form is saved locally. Saving a draft comment sends it to Codeup, where it stays private until you select it for publication. Unselected drafts remain private.

![Open source files show separate discussion counts and shortcuts to the Diff](docs/screenshots/editor-discussions.png)

![Selecting draft comments to publish with a review using sample data](docs/screenshots/codeup-draft-review.png)

[Repository picker](docs/screenshots/workspace.png) · [Member picker](docs/screenshots/member-picker.png) · [Description templates](docs/screenshots/description-templates.png) · [Worktree menu](docs/screenshots/codeup-comparison-menu.png) · [Full gallery](docs/screenshots/README.md)

## Permissions and local Git changes

The five required permissions cover basic review. You can leave all six optional permissions off. Sign-in and MR operations use the public Yunxiao OpenAPI at `openapi-rdc.aliyuncs.com`. For a read-only trial, use a [personal token with limited read access](docs/user-guide.md#connect-to-codeup).

- **IDE integration.** `events` and `editor.read` enable following the active file and showing discussion markers. `url.handle:codeup.aliyun.com` opens matching MR links in the IDE. `clipboard` enables copying links, paths and commit IDs.
- **Local Git operations.** `process:git` allows Git execution, including fetching missing commits during conflict checks and creating a worktree after confirmation. [Local conflict resolution](docs/user-guide.md#resolve-conflicts-locally) also uses `editor.read` to check for unsaved edits and `ide.commands` to open the native conflict dialog. Confirming can switch branches and start a merge. You commit and push manually.

See [permission scope and risks](docs/permissions.md) and [tested workflows and limitations](docs/compatibility.md).

## Try the offline sample

[Build and link Codeup Preview](docs/installation.md#development-builds). The sample uses synthetic data and needs only local storage. No Codeup account or Git project is required.

Choose **Tools → Codeup: Merge Requests → Codeup: All merge requests**. Look for **Sample**, open **!41** under **Open** and compare versions 1 and 3. Try **New merge request** without sending anything to Codeup.

## Project

[Release notes](https://github.com/wjqburning/openidea-codeup/releases/tag/v0.7.0) · [Changelog](CHANGELOG.md) · [Development](docs/development.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)

The original plugin code is licensed under [Apache-2.0](LICENSE). See [third-party material](docs/compatibility.md#third-party-material) for icon credits and dependency licenses.

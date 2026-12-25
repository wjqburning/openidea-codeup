# Codeup for OpenIDEA

[简体中文](README.zh-CN.md) · [Screenshots](docs/screenshots/README.md) · [User guide](docs/user-guide.md)

> [!NOTE]
> **[Codeup 0.4.0 Beta](https://github.com/wjqburning/openidea-codeup/releases/tag/v0.4.0)** requires [OpenIDEA 0.1.63](https://github.com/l0ng-ai/openidea/releases/tag/v0.1.63) or later with plugin API 1.26 support.
> [Install or upgrade](docs/installation.md#install-the-signed-beta) from the marketplace when listed, or use the signed release archive.
> In 0.4.0, switch between [repositories](docs/user-guide.md#multiple-repositories), publish selected drafts with a review and open a revision in a separate Git worktree. Six [read-only MCP tools](docs/user-guide.md#read-codeup-from-an-ai-agent) let an agent inspect reviews in the current project.
> Both MR tabs embed [native file review](https://github.com/l0ng-ai/openidea/pull/11842). Double-click a file to open [Diff discussions](https://github.com/l0ng-ai/openidea/pull/10618).

Create and review Alibaba Cloud Yunxiao Codeup merge requests (MRs) in OpenIDEA.
Keep your filters in the side panel while you compare versions, read discussions
and inspect checks in a separate editor tab for each request.

![Inline review with sample data](docs/screenshots/native-review.png)

## Try the offline sample from source

1. [Build OpenIDEA and link the sample plugin](docs/installation.md).
   See [host compatibility](docs/compatibility.md).
2. Open **Tools → Codeup: Merge Requests → Codeup: All merge requests** and look for **Sample**. No Codeup account or local Git project is needed.
3. Open **!41**, choose a file in **Overview** and compare versions in **Files**.
   Double-click a file to inspect it in a separate Diff editor. The inbox stays visible.
   Try **New merge request** to explore the creation form without sending anything.

## Working with a Codeup repository

- **Find a request.** Refresh detects the project's Git remote. Open an MR by link or number, search by title or filter by status, author, reviewer, type, target branch and label.
- **Create a request.** Use the Git branch menu to start a draft with its Codeup source preselected, or start from the inbox. Compare branches and commits, draft a Markdown description, add reviewers and link Projex work items.
- **Review a change.** Inspect the native file tree and Diff, publish comments from the editor tab or submit selected drafts with a review, manage discussions and check merge requirements.
- **Take action.** Review, edit or merge a request with your Codeup permissions. See the [tested workflows and limitations](docs/compatibility.md) before making changes.

Read the [permissions guide](docs/permissions.md) before connecting. Sign-in and merge request operations require network access to `openapi-rdc.aliyuncs.com`. Optional `process:git` can run Git and fetch missing commits during conflict checks. After confirmation, local resolution can switch branches and start a merge. It uses `editor.read` to check for unsaved edits and `ide.commands` to open OpenIDEA's conflict dialog. The plugin leaves the commit and push to you.

## Project

[Development](docs/development.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Changelog](CHANGELOG.md)

The original plugin code is licensed under [Apache-2.0](LICENSE).
See [third-party material](docs/compatibility.md#third-party-material) for icon credits and dependency licenses.

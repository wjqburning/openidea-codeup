# Codeup for OpenIDEA

[简体中文](README.zh-CN.md) · [Screenshots](docs/screenshots/README.md) · [User guide](docs/user-guide.md)

> [!WARNING]
> **0.3.0 is in development and has not been released.**
> On OpenIDEA v0.1.60 (API 1.23), use the signed [0.2.0 Beta](https://github.com/wjqburning/openidea-codeup/releases/tag/v0.2.0) and its [installation guide](https://github.com/wjqburning/openidea-codeup/blob/v0.2.0/docs/installation.md#install-the-signed-beta).
> Build the [pinned upstream OpenIDEA revision](docs/installation.md) with native Diff discussions ([#10618](https://github.com/l0ng-ai/openidea/pull/10618)) and line navigation ([#10773](https://github.com/l0ng-ai/openidea/pull/10773)).
> [#9620](https://github.com/l0ng-ai/openidea/pull/9620) provides the native review tool window.
> The editor tabs use a shared inline viewer while [#10234](https://github.com/l0ng-ai/openidea/issues/10234) tracks native embedding.

Create and review Alibaba Cloud Yunxiao Codeup merge requests (MRs) in OpenIDEA.
Keep your filters in the side panel while you compare versions, read discussions
and inspect checks in a separate editor tab for each request.

![Inline review with sample data](docs/screenshots/embedded.png)

## Try it offline

1. [Build OpenIDEA and link the sample plugin](docs/installation.md).
   See [host compatibility](docs/compatibility.md).
2. Open **Tools → Codeup: Merge Requests** and look for **Sample**. No Codeup account or local Git project is needed.
3. Open **!41**, choose a file in **Overview** and compare versions in **Files**.
   Choose **Native review** to inspect the same comparison in the Codeup tool window. The back arrow restores your list.
   Try **New merge request** to explore the creation form without sending anything.

## Working with a Codeup repository

- **Find a request.** Refresh detects the project's Git remote. Open an MR by link or number, search by title or filter by status, author, reviewer, type, target branch and label.
- **Create a request.** Compare branches and commits, draft a Markdown description, add reviewers and link Projex work items.
- **Review a change.** Inspect the native file tree and Diff, publish comments from the editor tab or submit selected drafts with a review, manage discussions and check merge requirements.
- **Take action.** Review, edit or merge a request with your Codeup permissions. Live write workflows are [still being verified](TODO.md). Use a disposable test repository.

Read the [permissions guide](docs/permissions.md) before connecting. Optional `process:git` can run Git and fetch missing commits during conflict checks. After confirmation, local resolution can switch branches and start a merge. It uses `editor.read` to check for unsaved edits and `ide.commands` to open OpenIDEA's conflict dialog. The plugin leaves the commit and push to you.

## Project

[Development](docs/development.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Changelog](CHANGELOG.md)

The original plugin code is licensed under [Apache-2.0](LICENSE).
See [third-party material](docs/compatibility.md#third-party-material) for icon credits and dependency licenses.

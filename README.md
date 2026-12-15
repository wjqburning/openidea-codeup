# Codeup for OpenIDEA

[简体中文](README.zh-CN.md) · [Screenshots](docs/screenshots/README.md) · [User guide](docs/user-guide.md)

> [!WARNING]
> **Development preview. This plugin is not ready for release or the marketplace.**
> OpenIDEA v0.1.59 lacks host APIs needed for the merge request list and embedded native Diff.
> Use the [OpenIDEA fork · `codex/codeup-integration`](https://github.com/wjqburning/openidea/tree/codex/codeup-integration)
> for development. The plugin uses the [upstream review SDK](https://github.com/l0ng-ai/openidea/pull/9620).
> [Embedding reviews in web tabs](https://github.com/l0ng-ai/openidea/issues/10234) still requires the fork.

Create and review Alibaba Cloud Yunxiao Codeup merge requests (MRs) in OpenIDEA.
Keep your filters in the side panel while you compare versions, read discussions
and inspect checks in a separate editor tab for each request.

![Codeup inbox and merge request overview in the OpenIDEA integration build, with simulated data](docs/screenshots/inbox.png)

## Try it offline

1. [Build the fork and link the sample plugin](docs/installation.md).
   The SDK pinned in [Cargo.toml](Cargo.toml) serves a different purpose. See [host compatibility](docs/compatibility.md).
2. Open **Tools → Codeup: Merge Requests** and look for **Sample**. No Codeup account or local Git project is needed.
3. Open **!41**, choose a file in **Overview** and compare versions in **Files**.
   Try **New merge request** to explore the creation form without sending anything.

## Working with a Codeup repository

- **Find a request.** Refresh detects the project's Git remote. Open an MR by link or number, search by title or filter by status, author, reviewer, type, target branch and label.
- **Create a request.** Compare branches and commits, draft a Markdown description, add reviewers and link Projex work items.
- **Review a change.** Inspect the native file tree and Diff, publish comments or submit selected drafts with a review, manage discussions and check merge requirements.
- **Take action.** Review, edit or merge a request with your Codeup permissions. Live write workflows are [still being verified](TODO.md). Use a disposable test repository.

Read the [permissions guide](docs/permissions.md) before connecting. Optional `process:git` can run Git and fetch missing commits during conflict checks. After confirmation, local resolution can switch branches and start a merge. It uses `editor.read` to check for unsaved edits and `ide.commands` to open OpenIDEA's conflict dialog. The plugin leaves the commit and push to you.

## Project

[Development](docs/development.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Changelog](CHANGELOG.md)

The original plugin code is licensed under [Apache-2.0](LICENSE).
See [third-party material](docs/compatibility.md#third-party-material) for the bundled Codeup templates.

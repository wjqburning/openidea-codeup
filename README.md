# Codeup for OpenIDEA

[简体中文](README.zh-CN.md) · [Screenshots](docs/screenshots/README.md) · [User guide](docs/user-guide.md)

> [!WARNING]
> **Development preview. This plugin is not ready for release or the marketplace.**
> This branch targets the official [OpenIDEA v0.1.60](https://github.com/l0ng-ai/openidea/releases/tag/v0.1.60) SDK and CLI.
> The plugin renders its own inbox, file tree and read-only Diff. The native integration stays on [main](https://github.com/wjqburning/openidea-codeup/tree/main).

Create and review Alibaba Cloud Yunxiao Codeup merge requests (MRs) in OpenIDEA.
Keep your filters in the side panel while you compare versions, read discussions
and inspect checks in a separate editor tab for each request.

![Embedded file tree and unified Diff in the standalone Codeup plugin, using simulated data](docs/screenshots/embedded.png)

## Get started

1. [Build and link Codeup](docs/installation.md) using the [matching OpenIDEA CLI](docs/compatibility.md).
2. Open a project with a Codeup Git remote. Choose **Tools → Codeup: Merge Requests** and select **Sign in to Yunxiao**.
3. Alternatively, save a personal access token under **Settings → Plugins → Installed → Codeup → Secrets** and refresh the list. See [account setup](docs/user-guide.md#connect-to-codeup).

## Working with a Codeup repository

- **Find a request.** Refresh detects the project's Git remote. Open an MR by link or number, search by title or filter by status, author, reviewer, type, target branch and label.
- **Create a request.** Compare branches and commits, draft a Markdown description, add reviewers and link Projex work items.
- **Review a change.** Inspect the embedded file tree and Diff or open a snapshot in the IDE, publish comments or submit selected drafts with a review, manage discussions and check merge requirements.
- **Take action.** Review, edit or merge a request with your Codeup permissions. Live write workflows are [still being verified](TODO.md). Use a disposable test repository.

Read the [permissions guide](docs/permissions.md) before connecting.
The plugin uses `net:openapi-rdc.aliyuncs.com` to sign in, verify the account, retrieve MR data and send your changes to Codeup and Projex. Optional `process:git` can run Git and fetch missing commits during conflict checks. After confirmation, local resolution can switch branches and start a merge. It uses `editor.read` to check for unsaved edits and `ide.commands` to open OpenIDEA's conflict dialog. The plugin leaves the commit and push to you.

## Project

[Development](docs/development.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Changelog](CHANGELOG.md)

The plugin code and its five original Markdown templates use [Apache-2.0](LICENSE).
See [NOTICE](plugin/NOTICE) for third-party credits and license texts.

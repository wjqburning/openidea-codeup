# Changelog

## 0.3.0 (unreleased)

- Show unresolved comment counts on individual MR editor tabs.
- Keep the filterable inbox, creation and detail tabs from 0.2.0 on the main branch.
- Open the same comparison in OpenIDEA's native review tool window using API 1.24.
  The inline viewer still supports side-by-side diffs and line comments.
- Read and reply to threads, publish line comments and resolve or reopen discussions in native review Diffs.
- Jump from a matched comment to its line in a read-only IDE Diff.
- Isolate reviews by window and invalidate stale comparisons on revision changes or tab closure.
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

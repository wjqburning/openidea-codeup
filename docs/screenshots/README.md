# Codeup in OpenIDEA

[English](../../README.md) · [简体中文](../../README.zh-CN.md) · [Installation](../installation.md)

## Editor discussions

OpenIDEA 0.1.64 editor components rendered with sample TypeScript files and discussion data. The two banners count unresolved threads independently.

![Reviewing two files with separate discussion counts and Diff shortcuts](editor-discussions.png)

## Review activity and inbox options

Headless Chrome with simulated Codeup responses.

The MCP example uses OpenIDEA 0.1.63's confirmation dialog and sample MR data.

![Confirming an agent's proposed MR title change before sending it to Codeup](mcp-confirmation.png)

![Two-line requests with branches and review indicators](codeup-request-rows.png)

![Choosing individual draft comments for a review](codeup-draft-review.png)

![Inbox shortcuts for split view, browser, links, branch names and reading status](codeup-split.png)

![Reusing recent searches and filter combinations](codeup-history.png)

![Built-in templates and a repository template in one menu](description-templates.png)

![Duplicate request warning and shortcut in the creation form](codeup-duplicate.png)

![Member picker showing your account and distinguishing two members with the same name](member-picker.png)

![Local comparison and separate worktree review in the source branch menu](codeup-comparison-menu.png)

![Review progress, file search and mapped discussions](reading-flow.png)

![Activity filters, reactions and subscriber controls](review-extras.png)

![Inline Markdown editing and subscriber selection](inline-edit.png)

![Composing a comment below the selected change](line-compose.png)

![Inbox ordering and creation date range](inbox-dates.png)

## Embedded native review · 内嵌原生评审

The official [OpenIDEA development build](../installation.md) renders the tree
and Diff for sample MR !41 on macOS. The offline plugin uses synthetic data.

![Native file review in the MR tab](native-review.png)

The inbox quick search example uses simulated requests in headless Chrome.

![Inbox with only matching requests shown](inbox-quick-find.png)

The [previous inline viewer](embedded.png) was captured with simulated data in headless Chrome.

## Merged request · 已合并的合并请求

The overview keeps metadata controls available after merge. This example
uses simulated data in headless Chrome.

![Title, description, reviewers, labels and work items on a merged request](merged-metadata.png)

The **+** button opens the same member picker when creating or viewing a request.

![Add members next to the reviewer button](add-reviewers.png)

**Key activity** shows the source versions, target updates, discussion and
review decision, followed by the current merge result. This example uses
simulated data in headless Chrome.

![Activity timeline and merge result](mr-activity.png)

## Commit list · 提交列表

Click a title or double-click a row to open its Diff in the MR tab. The
example uses simulated commits in headless Chrome.

![Commit rows with and without a longer message](commit-rows.png)

## Large comparisons · 大型对比

A simulated HTTP 413 from the changed-files endpoint leaves the description,
activity and commit history available. Captured in headless Chrome.

![Overview with an unavailable file comparison](mr-file-limit.png)

## Start from Git · 从 Git 分支新建

The creation form preselects the published source and a different default
target. The headless browser test uses sample branch data.

![Source selected from the Git branch menu](branch-source.png)

## Wide inbox and member selection · 宽屏列表与成员筛选

The count includes selections outside the current search. Captured with
sample data in headless Chrome.

![Wide inbox with a filtered member selection](inbox-wide.png)

## Inbox status tabs · 列表状态栏

The scope menu and actions share one row. The space on the right is reserved
for OpenIDEA's Options and Hide controls. Status tabs fit their displayed
totals. Captured in headless Chrome with simulated counts.

![Inbox with mixed count widths](inbox-status.png)

## Refreshing a review · 刷新评审

A simulated refresh in headless Chrome holds the file tree, totals, labels,
work items and draft comments in place until their requests finish.

![An overview while its data refreshes](refresh.png)

## Unlinked project · 未关联代码库

The inbox shows a notice and a refresh action when no Codeup remote is detected.
This example uses a simulated project in headless Chrome.

![Inbox without a Codeup remote](inbox-settings.png)

## Earlier integration prototype · 早期集成原型

The following examples show the [integration workbench](https://github.com/wjqburning/openidea/tree/codex/codeup-integration)
in headless Chrome with simulated repository, account and Git data. They
illustrate the connected controls without sending a review or starting a merge.

### Inbox · 合并请求列表

Filter requests on the left while keeping the active review open.

![MR status counts and filters alongside the active request](inbox.png)

### Create · 新建合并请求

Check the two branch tips, review commits and choose a description template.

![Branch selectors, title, WIP, description templates and reviewer fields](create.png)

Select all loaded matches in **Edit reviewers** and confirm the new list.
This browser test uses simulated members.

![Three selected reviewers in the creation form](reviewer-batch.png)

### Overview · 概览

Select a file, follow patch activity or read the review conversation.

![Version selectors, file tree, activity and reviewers](overview.png)

### Files · 文件改动

Selecting `price.ts` in the overview opens the host's side-by-side Diff in the same tab.

![OpenIDEA native tree and Diff showing the price formatter change](diff.png)

### Review · 提交评审

Check the request number and branch direction before submitting a review.

![Approval dialog with an optional review comment](review.png)

### Conflicts · 本地解冲突

A separate simulated conflict opens OpenIDEA's own file chooser.
See [local resolution](../user-guide.md#resolve-conflicts-locally) for the Git operations involved.

![OpenIDEA Conflicts dialog with two unresolved example files](conflicts.png)

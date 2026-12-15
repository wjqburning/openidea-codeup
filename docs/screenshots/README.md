# Codeup in OpenIDEA

[English](../../README.md) · [简体中文](../../README.zh-CN.md) · [Install the Beta](../installation.md)

## Standalone review · 独立版评审

The file tree and read-only Diff run inside the plugin on official OpenIDEA.
This headless Chrome capture uses simulated data from the web interaction tests.

![Embedded file tree and unified Diff](embedded.png)

## Native integration on main · 主分支原生集成

The following examples show the [integration workbench](https://github.com/wjqburning/openidea/tree/codex/codeup-integration)
in headless Chrome with simulated repository, account and Git data. They
illustrate the connected controls without sending a review or starting a merge.

### Inbox · 合并请求列表

Filter requests on the left while keeping the active review open.

![MR status counts and filters alongside the active request](inbox.png)

### Create · 新建合并请求

Check the two branch tips, review commits and choose a description template.

![Branch selectors, title, WIP, description templates and reviewer fields](create.png)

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

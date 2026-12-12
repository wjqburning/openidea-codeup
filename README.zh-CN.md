# Codeup for OpenIDEA

[English](README.md) · [界面截图](docs/screenshots/README.md) · [使用指南](docs/user-guide.md)

> [!WARNING]
> **目前是开发预览版，尚未达到正式发布或上架插件市场的条件。**
> 官方 OpenIDEA v0.1.59 仍缺少合并请求列表和内嵌原生 Diff 所需的宿主接口。
> 开发体验请用[我们维护的 OpenIDEA 分支 `codex/codeup-integration`](https://github.com/wjqburning/openidea/tree/codex/codeup-integration)。
> 单独合入 [#9620](https://github.com/l0ng-ai/openidea/pull/9620) 也还不够。

在 OpenIDEA 里创建和评审阿里云云效 Codeup 合并请求（MR）。左侧保留列表和筛选条件，每个 MR 在独立标签页打开，可以切换版本、查看讨论和检查结果。

![OpenIDEA 集成分支中的合并请求列表和详情，使用模拟数据](docs/screenshots/inbox.png)

## 先离线体验

1. 按[安装说明](docs/installation.md)编译宿主和离线插件。要复现这版宿主，可使用固定提交 [`dbf7f65`](https://github.com/wjqburning/openidea/commit/dbf7f65af01669e3ce1b41c661293ed65dcb0207)。[Cargo.toml](Cargo.toml) 锁定的是插件编译用的 SDK，详见[兼容性说明](docs/compatibility.md)。
2. 从「工具」菜单打开 Codeup 合并请求，确认状态栏带有示例标识。离线版只需本地存储权限，无需登录云效或打开 Git 仓库。
3. 打开 **!41**，在「概览」中点击文件，进入「文件改动」对比不同版本。也可以试用「新建合并请求」，操作不会提交到云效。

## 连接真实仓库后能做什么

- **查找合并请求**。刷新时重新识别当前项目的 Git 远端，支持标题搜索和按状态、发起人、评审人、类型、目标分支、类标筛选。
- **新建合并请求**。对比分支和提交，使用 Markdown 描述模板，添加评审人和关联 Projex 工作项。
- **评审代码**。使用 OpenIDEA 原生文件树和 Diff，添加行评论，跟进未解决的讨论，查看合并条件。
- **处理合并请求**。按账号权限评审、编辑或合并。真实写入流程[仍待完整验证](TODO.md)，请用专用测试仓库。

连接前请阅读[权限说明](docs/permissions.md)。可选的 `process:git` 允许执行 Git，检测冲突时会按需拉取缺失的提交。本地解冲突还会通过 `editor.read` 检查未保存的编辑，经确认后可能切换分支并开始合并，再通过 `ide.commands` 打开宿主冲突窗口。提交和推送由你手动完成。

## 项目资料

[开发指南](docs/development.md) · [参与贡献](CONTRIBUTING.md) · [安全反馈](SECURITY.md) · [变更记录](CHANGELOG.md)

插件原创代码采用 [Apache-2.0](LICENSE) 协议。内置的 Codeup 描述模板另见[第三方内容说明](docs/compatibility.md#third-party-material)。

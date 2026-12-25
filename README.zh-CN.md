# Codeup for OpenIDEA

[English](README.md) · [界面截图](docs/screenshots/README.md) · [使用指南](docs/user-guide.md)

> [!NOTE]
> **[Codeup 0.4.0 Beta](https://github.com/wjqburning/openidea-codeup/releases/tag/v0.4.0)** 需要 [OpenIDEA 0.1.63](https://github.com/l0ng-ai/openidea/releases/tag/v0.1.63) 或支持插件 API 1.26 的更新版本。
> 市场上架后可直接安装或更新，也可以按[安装说明](docs/installation.md#install-the-signed-beta)使用已签名的发布包。
> 0.4.0 支持[多仓库切换](docs/user-guide.md#multiple-repositories)、勾选草稿随评审发布、在独立 Git 工作树中查看指定版本，并提供六个[只读 MCP 工具](docs/user-guide.md#read-codeup-from-an-ai-agent)供智能体查询当前项目的评审信息。
> 新建和详情页均已[内嵌原生文件树和 Diff](https://github.com/l0ng-ai/openidea/pull/11842)。双击文件可打开独立的原生 Diff 查看讨论。

在 OpenIDEA 里创建和评审阿里云云效 Codeup 合并请求（MR）。左侧保留列表和筛选条件，每个 MR 在独立标签页打开，可以切换版本、查看讨论和检查结果。

![使用模拟数据的页内文件对比](docs/screenshots/native-review.png)

## 从源码构建离线示例

1. 按[安装说明](docs/installation.md)编译宿主和离线插件。[Cargo.toml](Cargo.toml) 锁定的是插件编译用的 SDK，详见[兼容性说明](docs/compatibility.md)。
2. 从「工具 → Codeup：合并请求」选择「Codeup：全部合并请求」，确认状态栏带有示例标识。离线版只需本地存储权限，无需登录云效或打开 Git 仓库。
3. 打开 **!41**，在「概览」中点击文件，进入「文件改动」对比不同版本。也可以试用「新建合并请求」，操作不会提交到云效。

## 连接真实仓库后能做什么

- **查找合并请求**。刷新时重新识别当前项目的 Git 远端，支持用链接或编号打开 MR、搜索标题和按状态、发起人、评审人、类型、目标分支、类标筛选。
- **新建合并请求**。联网版可从 Git 分支菜单新建，自动填入已推送的源分支。也可以从列表新建。对比分支和提交，使用 Markdown 描述模板，添加评审人和关联 Projex 工作项。
- **评审代码**。使用 OpenIDEA 原生文件树和 Diff，发布行评论或随评审提交勾选的草稿，解决或重新打开讨论，查看合并条件。
- **处理合并请求**。按账号权限评审、编辑或合并。操作前请查看[已验证的流程和限制](docs/compatibility.md)。

连接前请阅读[权限说明](docs/permissions.md)。登录和操作合并请求需要访问 `openapi-rdc.aliyuncs.com`。可选的 `process:git` 允许执行 Git，检测冲突时会按需拉取缺失的提交。本地解冲突还会通过 `editor.read` 检查未保存的编辑，经确认后可能切换分支并开始合并，再通过 `ide.commands` 打开宿主冲突窗口。提交和推送由你手动完成。

## 项目资料

[开发指南](docs/development.md) · [参与贡献](CONTRIBUTING.md) · [安全反馈](SECURITY.md) · [变更记录](CHANGELOG.md)

插件原创代码采用 [Apache-2.0](LICENSE) 协议。图标与依赖的授权见[第三方内容说明](docs/compatibility.md#third-party-material)。

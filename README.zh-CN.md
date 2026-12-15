# Codeup for OpenIDEA

[English](README.md) · [界面截图](docs/screenshots/README.md) · [使用指南](docs/user-guide.md)

> [!IMPORTANT]
> **0.2.0 Beta** 适用于官方 [OpenIDEA v0.1.60](https://github.com/l0ng-ai/openidea/releases/tag/v0.1.60)，使用插件 API 1.23。请先了解[已验证的流程和限制](docs/compatibility.md)。
> 列表、文件树和只读 Diff 由插件渲染，可单独打开 IDE 原生 Diff。
> 原生内嵌版保留在 [main](https://github.com/wjqburning/openidea-codeup/tree/main)。

在 OpenIDEA 里创建和评审阿里云云效 Codeup 合并请求（MR）。左侧保留列表和筛选条件，每个 MR 在独立标签页打开，可以切换版本、查看讨论和检查结果。

![独立版插件的文件树和统一 Diff，使用模拟数据](docs/screenshots/embedded.png)

## 安装与登录

1. 按[安装说明](docs/installation.md)安装签名测试版，或从源码编译并链接插件。
2. 打开 Git 远端指向 Codeup 的项目，从「工具」菜单打开 Codeup 合并请求，点击「登录云效」并在浏览器中授权。
3. 也可以进入「设置 → 插件 → 已安装 → Codeup → Secrets」，保存「云效个人访问令牌」后刷新列表。详见[账号设置](docs/user-guide.md#connect-to-codeup)。

## 连接真实仓库后能做什么

- **查找合并请求**。刷新时重新识别当前项目的 Git 远端，支持用链接或编号打开 MR、搜索标题和按状态、发起人、评审人、类型、目标分支、类标筛选。
- **新建合并请求**。对比分支和提交，使用 Markdown 描述模板，添加评审人和关联 Projex 工作项。
- **评审代码**。使用插件内嵌文件树和 Diff，发布行评论或随评审提交勾选的草稿，解决或重新打开讨论，查看合并条件。
- **处理合并请求**。按账号权限评审、编辑或合并。这些操作会修改云效数据，建议先用专用测试仓库试用。

连接前请阅读[权限说明](docs/permissions.md)。插件通过 `net:openapi-rdc.aliyuncs.com` 登录、核对账号、读取 MR 数据，并将你确认的改动提交给 Codeup 和 Projex。可选的 `process:git` 允许执行 Git，检测冲突时会按需拉取缺失的提交。本地解冲突还会通过 `editor.read` 检查未保存的编辑，经确认后可能切换分支并开始合并，再通过 `ide.commands` 打开宿主冲突窗口。提交和推送由你手动完成。

## 项目资料

[开发指南](docs/development.md) · [参与贡献](CONTRIBUTING.md) · [安全反馈](SECURITY.md) · [变更记录](CHANGELOG.md)

插件代码和五份原创 Markdown 模板采用 [Apache-2.0](LICENSE) 协议。第三方署名和许可文本见 [NOTICE](plugin/NOTICE)。

# Codeup for OpenIDEA

[English](README.md) · [功能列表](#功能列表) · [下载 0.7.0 Beta](https://github.com/wjqburning/openidea-codeup/releases/download/v0.7.0/wjqburning.codeup-0.7.0-beta.zip) · [安装说明](docs/installation.md#install-the-signed-beta) · [使用指南](docs/user-guide.md) · [界面截图](docs/screenshots/README.md)

在 OpenIDEA 里创建、评审和合并阿里云云效 Codeup 的合并请求（MR）。左侧保留列表和筛选条件，每个 MR 在独立标签页打开，方便对比版本、查看讨论和检查 CI 结果。

![使用示例数据在 OpenIDEA 中并排查看 MR 列表、文件树和原生 Diff](docs/screenshots/native-review.png)

## 安装并打开第一个 MR

**Codeup 0.7.0 Beta** 需要 [OpenIDEA 0.1.64](https://github.com/l0ng-ai/openidea/releases/tag/v0.1.64) 或支持插件 API 1.27 的更新版本。

**从 0.6.0 升级**时，可保留现有登录和权限选择，39 个 MCP 工具名称不变。仍在使用 OpenIDEA 0.1.63 的用户请继续使用 [0.6.0 Beta](https://github.com/wjqburning/openidea-codeup/releases/tag/v0.6.0)。

1. 在「设置 → 插件 → 插件市场」搜索 **Codeup**，确认发布者是 **wjqburning**，选择 0.7.0 版本的「安装」或「更新」。如果市场仍显示 0.6.0，可下载[已签名的 Beta 压缩包](https://github.com/wjqburning/openidea-codeup/releases/download/v0.7.0/wjqburning.codeup-0.7.0-beta.zip)，按[安装说明](docs/installation.md#install-the-signed-beta)校验并安装。压缩包内含本地市场索引、插件和截图。
2. 打开 Git 远端指向 Codeup 的项目，在 **Codeup** 工具窗口选择「登录云效」，在浏览器中核对并确认授权。同一安装中的多个仓库共用一次登录。
3. 从列表选择 MR，或用「云端搜索」输入标题、编号或链接。单击文件在当前页预览，双击文件打开独立 Diff 编辑器查看讨论。

如果没有识别到仓库，请确认当前项目有指向 `codeup.aliyun.com` 的 Git 远端，然后点击「刷新」。也可以直接在 OpenIDEA 中[克隆 Codeup 仓库](docs/user-guide.md#clone-a-codeup-repository)。

**从 0.5.0 升级**时，直接更新即可保留登录和本地数据，权限不变。原有 6 个 MCP 工具均已改名，旧名称不再生效。请刷新客户端工具列表，按[迁移表](CHANGELOG.md#mcp-tool-names)更新提示词、脚本和允许列表。例如，将 `wjqburning_codeup__get_mr` 改为 `wjqburning_codeup__mr_get`。

## 功能列表

| 功能 | 0.7.0 Beta 支持的操作 |
| --- | --- |
| [账号与登录](docs/user-guide.md#connect-to-codeup) | 浏览器 OAuth 登录、自动续期、个人令牌。多个仓库共用登录，Local 开发版的 OAuth 凭据独立保存。 |
| [仓库接入](docs/user-guide.md#clone-a-codeup-repository) | 按 Git 远端自动识别仓库。按组织浏览仓库，通过 SSH 或 HTTPS 克隆。 |
| [多仓库工作区](docs/user-guide.md#multiple-repositories) | 切换工作目录，分别保留筛选、选中项和草稿。授权 `events` 和 `editor.read` 后可跟随当前文件切换仓库。 |
| [MR 列表](docs/user-guide.md#find-a-merge-request) | 切换「我发起的」「待我评审」「全部合并请求」。查看状态计数、分支、冲突和未解决讨论。 |
| [搜索与筛选](docs/user-guide.md#recent-searches-and-current-branch) | 按标题、编号或链接查找。按状态、发起人、评审人、类型、目标分支、类标和创建日期筛选，复用最近 10 组搜索和筛选。 |
| [IDE 快捷操作](docs/user-guide.md#ide-shortcuts) | 连按两次 **Shift** 搜索已加载的 MR。用 **Alt+Enter** 在右侧打开，从 Git 分支菜单查找当前分支的 MR。开启链接接管后在 IDE 内打开匹配的 Codeup 链接，`/change/42/diffs` 直达「文件改动」。 |
| [已读与提醒](docs/user-guide.md#reading-status-and-reminders) | 标记已读或未读，在状态栏查看待评审数量。可分别开启列表可见时的五分钟刷新和评审通知，默认均关闭。 开启 `events` 后，切回 IDE 窗口会检查可见的列表和 MR。 |
| [新建 MR](docs/user-guide.md#create-a-merge-request) | 从列表或已推送的分支发起，检查重复请求，对比分支和提交。支持本地草稿、WIP、Markdown 预览、描述模板、提交说明和云效 AI 评审（需组织开通）。 |
| [成员与关联信息](docs/user-guide.md#manage-the-request) | 搜索和批量选择评审人、订阅人，识别本人和同名成员。管理类标，关联或取消关联 Projex 工作项。 |
| [概览与动态](docs/user-guide.md#open-the-overview) | 查看合并条件、版本、评审决定和讨论。按事件类型、版本、文件或解决状态筛选动态。 |
| [版本与提交对比](docs/user-guide.md#compare-versions-and-commits) | 用原生文件树和 Diff 对比基线与源版本或两个源版本。双击提交查看相对第一父提交的改动，也可在本地 Git 中比较两个已有提交。 |
| [逐文件评审](docs/user-guide.md#review-files-in-the-mr-tab) | 搜索路径，按改动类型、已读状态或未解决讨论筛选。标记已读并跳到下一文件，记录评审版本后可查看上次评审以来的变化。 |
| [评论与讨论](docs/user-guide.md#discuss-a-change) | 发布全局评论或行评论，保存评论草稿，回复、解决或重新打开讨论。双击文件进入独立 Diff，跳转到讨论所在行。 |
| [编辑器讨论标记](docs/user-guide.md#editor-discussions) | 开启 `events` 和 `editor.read` 后，可同时检查最多 8 个已打开且未修改的文件。文件顶部显示待解决讨论数，点击可跳到 Diff 中的首条讨论。 |
| [提交评审](docs/user-guide.md#review-and-merge) | 选择通过或要求修改，附上评审意见，勾选随本次评审一起发布的评论草稿。 |
| [自动化检查](docs/user-guide.md#inspect-automated-checks) | 查看必需检查、执行耗时、质量门槛和构建详情。检查页可见时，运行中的检查约每 15 秒刷新一次。 |
| [编辑与状态管理](docs/user-guide.md#manage-the-request) | 按权限修改已开启、已合并或已关闭 MR 的标题、描述和评审人。支持切换 WIP、关闭和重新打开 MR。 |
| [合并与分支清理](docs/user-guide.md#review-and-merge) | 核对合并条件、选择合并方式。默认保留远端源分支，符合条件时可确认删除。 |
| [独立工作树](docs/user-guide.md#review-in-a-separate-git-worktree) | 允许 `process:git` 后，可在新窗口检出同仓库 MR 的指定源版本，当前工作目录和分支保持不变。 |
| [本地冲突处理](docs/user-guide.md#resolve-conflicts-locally) | 按需授权后检测冲突，经确认后打开 OpenIDEA 原生冲突解决窗口。提交和推送由你手动完成。 |
| [AI 智能体与 MCP](docs/user-guide.md#read-codeup-from-an-ai-agent) | 39 个工具。17 项查询涵盖 MR、版本、文件、检查、讨论、草稿、增量评审、动态和工作项等。可直接打开 MR、创建私有草稿。其余 20 项操作需在 IDE 确认，包括发布选中草稿、评审、新建和编辑 MR、切换 WIP、管理评审人和订阅人、创建和关联类标、关联和解绑工作项及合并。 |

**草稿保存在哪里？** 新建 MR 的表单保存在本机。评论草稿会保存到云效，仅自己可见。提交评审时只发布勾选的评论，未勾选的仍为私有草稿。

![分屏查看两个源文件的待解决讨论数，分别跳转到对应的 Diff](docs/screenshots/editor-discussions.png)

![使用示例数据选择随评审发布的评论草稿](docs/screenshots/codeup-draft-review.png)

[仓库切换](docs/screenshots/workspace.png) · [成员选择器](docs/screenshots/member-picker.png) · [描述模板](docs/screenshots/description-templates.png) · [工作树菜单](docs/screenshots/codeup-comparison-menu.png) · [全部截图](docs/screenshots/README.md)

## 权限与本地 Git 操作

基础评审只需五项必需权限，六项可选权限都可以关闭。登录和 MR 操作使用云效公开 OpenAPI，访问域名为 `openapi-rdc.aliyuncs.com`。如需只读试用，可使用[仅授予必要读取权限的个人令牌](docs/user-guide.md#connect-to-codeup)。

- **跟随当前文件和显示讨论标记**需要 `events` 和 `editor.read`。`url.handle:codeup.aliyun.com` 用于在 IDE 内打开匹配的 MR 链接，`clipboard` 用于复制链接、路径和提交 ID。
- **本地 Git 操作**需要 `process:git`。它允许执行 Git 命令，包括检测冲突时拉取缺失的提交，以及经确认后创建独立工作树。[本地解决冲突](docs/user-guide.md#resolve-conflicts-locally)还需要 `editor.read` 检查未保存的编辑，以及 `ide.commands` 打开原生冲突窗口。确认后可能切换分支并开始合并，提交和推送由你手动完成。

详见[权限范围与风险](docs/permissions.md)和[已验证的流程与限制](docs/compatibility.md)。

## 试用离线示例

按[开发版安装说明](docs/installation.md#development-builds)编译并链接 Codeup Preview。示例使用模拟数据，只需本地存储权限，无需云效账号或 Git 项目。

选择「工具 → Codeup：合并请求 → Codeup：全部合并请求」，确认状态栏带有示例标识。在「已开启」中打开 **!41**，对比版本 1 和 3。也可以试用「新建合并请求」，操作不会提交到云效。

## 项目资料

[发布说明](https://github.com/wjqburning/openidea-codeup/releases/tag/v0.7.0) · [变更记录](CHANGELOG.md) · [开发指南](docs/development.md) · [参与贡献](CONTRIBUTING.md) · [安全反馈](SECURITY.md)

插件原创代码采用 [Apache-2.0](LICENSE) 协议。图标和依赖的授权见[第三方内容说明](docs/compatibility.md#third-party-material)。

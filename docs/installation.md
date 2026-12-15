# Install Codeup for OpenIDEA

This branch targets the official [OpenIDEA v0.1.60](https://github.com/l0ng-ai/openidea/releases/tag/v0.1.60).
Use the codex/standalone-review checkout and a separate plugins directory
if the native version is already linked. Both versions use the same plugin ID.
See [compatibility](compatibility.md).

## Install the signed Beta

If **Codeup** by **wjqburning** appears in **Settings → Plugins → Marketplace**,
install it there. Check the plugin ID `wjqburning.codeup`. For early access
before a listing reaches your marketplace, use the local catalog below.

1. Get `wjqburning.codeup-0.2.0-beta.zip` from [GitHub Releases](https://github.com/wjqburning/openidea-codeup/releases).
   Extract it into a dedicated folder. Keep `index.json` and the signed
   `.oiplugin` file together. From the extracted folder, run
   `shasum -a 256 -c SHA256SUMS` and compare the signing key in `index.json`
   with the public key below. Stop if either check fails.
2. In **Settings → Plugins**, open the gear menu and choose **Plugin Repository**.
   Note the current address. Enter the absolute path to the **file**,
   for example `/Users/alice/Downloads/codeup/index.json`, and save.
   This temporarily replaces the catalog and its trusted publisher list.
3. Choose **Codeup → Install** or **Update**. Review the [permissions](permissions.md).
   For basic review, clear all four optional permissions. On macOS, OpenIDEA
   v0.1.60 preselected `editor.read` on a fresh install. Check for **0/4**.
4. Verify **Installed → Codeup** shows **0.2.0** running. Restore the previous
   repository address, or clear it and save to restore the default marketplace.
   [Connect to Codeup](#3-connect-to-codeup). If an old MR tab prompts you
   to reopen it, select the MR again in the inbox.

Publisher **wjqburning** uses this Ed25519 public key for the Beta.

```text
fCkDxtl0b2BfmPUCHVAw2WjBAJjuLYlj0x8Ajau0Ok8=
```

### 中文安装说明

在「设置 → 插件 → 插件市场」查找发布者为 `wjqburning` 的 Codeup。
尚未上架时，可从 [GitHub Releases](https://github.com/wjqburning/openidea-codeup/releases)
下载上面的 ZIP 并解压。在解压目录执行 `shasum -a 256 -c SHA256SUMS`，
核对 `index.json` 中的公钥与上方一致，校验有误请停止安装。

1. 点击插件页齿轮，选择「插件仓库」，记下原地址。填入解压后 **index.json 文件的绝对路径** 并保存。
2. 安装或更新 Codeup。日常评审只需五项必需权限。取消预选的 `editor.read`，确认可选权限为 **0/4**。
3. 在「已安装」确认 0.2.0 正在运行。恢复原仓库地址，使用默认市场时留空保存即可。
4. [登录云效](../README.zh-CN.md#安装与登录)。如旧详情页提示重新打开，从合并请求列表再次选择即可。

## Build from source

For development, follow steps 1 and 2 below. If you installed the signed
package, skip to [step 3](#3-connect-to-codeup).

## 1. Build the host and CLI

Follow OpenIDEA's [platform prerequisites](https://github.com/l0ng-ai/openidea/blob/v0.1.60/docs/en/contribute/setup.mdx)
for Rust, Node, pnpm and Tauri. In a new parent directory, use the following
commands in a POSIX shell.

```sh
git clone --branch v0.1.60 https://github.com/l0ng-ai/openidea.git openidea
cd openidea
pnpm install --frozen-lockfile
cargo build --locked -p ide-host --bin openidea-plugin
pnpm tauri dev
```

Leave the desktop host running. A browser-only frontend cannot load the
Wasm component. In a second terminal, start in the same parent directory.

```sh
cd openidea
export PATH="$PWD/target/debug:$PATH"
pnpm dev:status
```

Read the `identifier` for this checkout. Set `OPENIDEA_PLUGINS_DIR` to that
instance's **user data** directory followed by `/plugins`. Replace
`<identifier>` in the appropriate example before running it.

| Platform | Default path |
| --- | --- |
| macOS | `$HOME/Library/Application Support/<identifier>/plugins` |
| Linux | `${XDG_DATA_HOME:-$HOME/.local/share}/<identifier>/plugins` |
| Windows | `%APPDATA%\<identifier>\plugins` |

If you set `OPENIDEA_DATA_DIR` when starting the host, use
`$OPENIDEA_DATA_DIR/<identifier>/plugins` instead. The CLI otherwise defaults
to the installed IDE's location. Keep this terminal for the following steps.

```sh
# macOS example
export OPENIDEA_PLUGINS_DIR="$HOME/Library/Application Support/<identifier>/plugins"
cd ../openidea-codeup
```

## 2. Build and link Codeup

Use rustup so [rust-toolchain.toml](../rust-toolchain.toml) selects Rust 1.99.1
and `wasm32-wasip2` in the plugin directory. Building may download dependencies.

```sh
scripts/build.sh
openidea-plugin link plugin
openidea-plugin links
```

The script runs `openidea-plugin check` when the CLI is on `PATH`. Look for
`wjqburning.codeup` and `ok`. Open **Settings → Plugins → Installed →
Linked for development**, review the [permissions](permissions.md) and enable
**Codeup**. All builds connect to the real service. Use a dedicated test
repository for write operations.

## 3. Connect to Codeup

Open a project with a Codeup Git remote and leave **Repository** blank for
automatic detection. Choose **Tools → Codeup: Merge Requests** and select
**Sign in to Yunxiao**. Alternatively, save a **Yunxiao personal access token**
under **Settings → Plugins → Installed → Codeup → Secrets**. See
[Connect to Codeup](user-guide.md#connect-to-codeup). Choose **Refresh**
after switching remotes, projects or credentials.

## Refresh or remove

- Rebuild the plugin, then use **Reload** in the plugin's settings. Reopen MR tabs if prompted.
- To remove the link, run `openidea-plugin unlink plugin` in the same terminal and reopen plugin settings.
- If the plugin is missing, check `openidea-plugin links`, the host identifier and the plugins directory. Verify the CLI and host versions match the SDK in this branch.

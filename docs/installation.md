# Run the development preview

This branch targets the official [OpenIDEA v0.1.60](https://github.com/l0ng-ai/openidea/releases/tag/v0.1.60).
Use the codex/standalone-review checkout and a separate plugins directory
if the native version is already linked. Both versions use the same plugin ID.
See [compatibility](compatibility.md).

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

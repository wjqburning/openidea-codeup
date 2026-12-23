# Run the development preview

For OpenIDEA v0.1.60 (API 1.23), follow the [signed 0.2.0 Beta installation instructions](https://github.com/wjqburning/openidea-codeup/blob/v0.2.0/docs/installation.md#install-the-signed-beta).

Both 0.3.0 builds use the official OpenIDEA SDK pinned in [Cargo.toml](../Cargo.toml).
Use the same upstream revision for the CLI and desktop app. Both plugin manifests require API 1.26. The SDK, CLI and desktop must support embedded review, remote search and asynchronous HTTP requests (`net.start`). Earlier development builds labelled 1.26 may lack the last interface.
See [compatibility](compatibility.md).

## 1. Build the host and CLI

Follow OpenIDEA's [platform prerequisites](https://github.com/l0ng-ai/openidea/blob/main/docs/en/contribute/setup.mdx)
for Rust, Node, pnpm and Tauri. Run the following in a new directory in a POSIX shell.

```sh
git clone https://github.com/l0ng-ai/openidea.git openidea
git -C openidea switch --detach ffee54d5223f8645c00e8497ed934184de9da2f2
git clone https://github.com/wjqburning/openidea-codeup.git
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

## 2. Start offline

Use rustup so [rust-toolchain.toml](../rust-toolchain.toml) selects Rust 1.99.1
and `wasm32-wasip2` in the plugin directory. Building may download dependencies.
Once loaded, the sample uses synthetic data and requests only local storage.

```sh
scripts/build.sh --preview
openidea-plugin link target/preview/plugin
openidea-plugin links
```

The script runs `openidea-plugin check` when the CLI is on `PATH`. Look for
`wjqburning.codeup-preview` and `ok`. Open **Settings → Plugins → Installed →
Linked for development**, review the permissions for **Codeup Preview** and
enable it. Choose a scope under **Tools → Codeup: Merge Requests** or run **Codeup: Merge Requests** from Find Action.

The status line should include **Sample**. Choose **All merge requests** and
**Open** to find **!41**. Compare source versions
1 and 3, inspect a single commit, read a file discussion and expand the failing
required check. Try **New merge request** with the sample branches.

## 3. Connect to Codeup only if needed

Use a test account and a disposable repository. To avoid duplicate commands,
unlink the sample first. Review [permissions](permissions.md) before enabling
the live plugin.

```sh
openidea-plugin unlink target/preview/plugin
scripts/build.sh
openidea-plugin link plugin
```

In **Settings → Plugins**, enable **Codeup** (`wjqburning.codeup`). Sign in
through the browser or configure a personal access token as described in
[Connect to Codeup](user-guide.md#connect-to-codeup). Leave **Repository**
blank for automatic remote detection. Choose **Refresh** after switching
remotes, projects or credentials.

## Refresh or remove

- Rebuild the same variant, then use **Reload** in the plugin's settings. Reopen MR tabs if prompted.
- To remove the link, run `openidea-plugin unlink plugin` or `openidea-plugin unlink target/preview/plugin` in the same terminal and reopen plugin settings.
- If the plugin is missing, check `openidea-plugin links`, the host identifier and the plugins directory. If validation rejects `review` or a Diff import, check both the CLI and the running host against the revision above.

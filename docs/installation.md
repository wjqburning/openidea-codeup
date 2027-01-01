# Install Codeup for OpenIDEA

## Install the signed Beta

Use [OpenIDEA 0.1.64](https://github.com/l0ng-ai/openidea/releases/tag/v0.1.64) or a later release compatible with plugin API 1.27.
In **Settings → Plugins → Marketplace**, search for **Codeup** by **wjqburning**.
When **0.7.0** appears, choose **Install** or **Update**. Update 0.6.0 in place to keep the existing plugin ID, credentials and local data.
On OpenIDEA 0.1.63, use [0.6.0 Beta](https://github.com/wjqburning/openidea-codeup/releases/tag/v0.6.0).
The publisher key, five required permissions, six optional permissions and 39 MCP tool names are unchanged from 0.6.0.
Enable `events` to check visible reviews on window focus. Also enable `editor.read` for discussion markers and file banners.

**MCP users upgrading from 0.5.0** should refresh the client tool list and
update saved prompts, scripts and allowlists. All six old names have been
retired. See the [migration table](../CHANGELOG.md#mcp-tool-names).

Check for a Git remote on `codeup.aliyun.com`. Manual
organization and repository overrides no longer apply. If the inbox cannot
find the repository, check the project's Git mappings and choose **Refresh**.
If the marketplace still offers 0.6.0, check the IDE version and use the signed archive below while the listing is pending.

1. Download `wjqburning.codeup-0.7.0-beta.zip` from [the 0.7.0 Beta release](https://github.com/wjqburning/openidea-codeup/releases/tag/v0.7.0).
   Extract it into a dedicated folder. Keep `index.json`, the signed `.oiplugin`, the `screenshots/` folder and `SHA256SUMS` together.
2. From that folder, run `shasum -a 256 -c SHA256SUMS` on macOS or `sha256sum -c SHA256SUMS` on Linux.
   Compare the package digest and the publisher key in `index.json` with the values below.
   Stop if they differ.
3. In **Settings → Plugins**, open the gear menu, choose **Plugin Repository** and note the current address.
   Enter the absolute path to the extracted `index.json` file and save. This temporarily replaces the catalog and its trusted publisher list.
4. Select **Codeup** and choose **Install** or **Update**. Check the [permissions](permissions.md) in either installation flow.
   Basic review uses the five required permissions. For a minimal installation, clear any preselected options and leave all six optional permissions unchecked.
5. Check **Installed → Codeup** for version **0.7.0** and make sure the plugin is enabled. Open the Codeup tool window to activate it.
   Restore the previous repository address, or clear it to return to the default marketplace.
   [Connect to Codeup](user-guide.md#connect-to-codeup) and refresh the inbox. Reopen old MR tabs from the inbox if prompted. If a New MR tab has expired, close it and use the same repository and entry point (inbox or specific branch) to reopen your saved local draft.

| Release check | Expected value |
| --- | --- |
| Publisher Ed25519 key | `fCkDxtl0b2BfmPUCHVAw2WjBAJjuLYlj0x8Ajau0Ok8=` |
| Signed package SHA-256 | `cff875b4f16032d51406963a57ef2fee2492efebad43331abb891fd05c210bdc` |

## Development builds

The following steps build the current source and offline sample. Use OpenIDEA 0.1.64 (API 1.27) for editor notices. To reproduce the release, check out Codeup `v0.7.0` and OpenIDEA `v0.1.64`.
See [compatibility](compatibility.md).

## 1. Build the host and CLI

Follow OpenIDEA's [platform prerequisites](https://github.com/l0ng-ai/openidea/blob/main/docs/en/contribute/setup.mdx)
for Rust, Node, pnpm and Tauri. Run the following in a new directory in a POSIX shell.

```sh
git clone https://github.com/l0ng-ai/openidea.git openidea
git -C openidea switch --detach v0.1.64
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
[Connect to Codeup](user-guide.md#connect-to-codeup). The plugin detects Codeup Git remotes
automatically. Choose **Refresh** after switching remotes, projects or credentials.

## Refresh or remove

- Rebuild the same variant, then use **Reload** in the plugin's settings. Reopen MR tabs if prompted.
- To remove the link, run `openidea-plugin unlink plugin` or `openidea-plugin unlink target/preview/plugin` in the same terminal and reopen plugin settings.
- If the plugin is missing, check `openidea-plugin links`, the host identifier and the plugins directory. If validation rejects `review` or a Diff import, check both the CLI and the running host against the revision above.

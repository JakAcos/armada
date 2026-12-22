# Development

## First checkout

Install [Vite+](https://viteplus.dev/guide/) (`vp` provides the pinned Node version from `package.json`):

```sh
curl -fsSL https://vite.plus | bash
# Windows PowerShell: irm https://vite.plus/ps1 | iex
```

On Windows, clone with long paths enabled so `.repos/` checks out cleanly:

```powershell
git clone -c core.longpaths=true https://github.com/pingdotgg/t3code.git
```

From the repository root:

```sh
vp i
vp run dev
```

Open the pairing URL printed by the dev runner (the bare origin does not authenticate a new browser). Prefer a container? See [Dev container](./01_devcontainer.md).

## Forge mirror (optional)

GitHub is the source of truth; [source.tanstack.com/@pingdotgg/t3code](https://source.tanstack.com/@pingdotgg/t3code) is a two-way mirror for parallel agent work:

```sh
git remote set-url origin https://source.tanstack.com/@pingdotgg/t3code.git
git remote add github https://github.com/pingdotgg/t3code.git
src auth login --web && src auth setup-git
```

With `origin` on the mirror, use `src` instead of `gh`. PRs into `main` still merge on GitHub, and numbers can differ between forges—use the GitHub number in text that reaches GitHub.

## Running dev servers

- `vp run dev` (server + web), `vp run dev:desktop` (Electron), `vp run dev:server`, `vp run dev:web`. See [apps/mobile/README.md](../../apps/mobile/README.md) for mobile.
- `vp run dev:rune` builds and starts Armada's experimental Rune desktop. Install stable Rust with Cargo and run `vp i` first. The first build downloads the pinned Rune revision. This window starts its own Node server on loopback by default with data under `.t3/armada` in this checkout. Closing the window stops that server. Run `cargo test --locked --manifest-path native/armada/Cargo.toml` for the native tests.
- Use **Settings → Import projects and threads** on the machine that holds your agent sessions. Review the preselected projects, then import. The [import limits](../user/welcome-page.md#import-limits) apply to each pass. You can stop between projects and scan again to pick up remaining conversations.
- Open **Settings → Server settings** to change defaults on the selected machine. Project overrides still apply. Armada disables T3 analytics for its bundled CLI and the servers it launches, including new SSH servers. Connecting to a running server leaves that server's configuration alone. Use **Review report** in a thread to copy feedback locally or decline it. Message text is excluded unless you choose **Include messages**.
- Open **Usage** with Ctrl+U (Cmd+U on macOS) or the command palette to see cost, tokens and provider limits for the selected environment, not a total across connections. Attach files with the paperclip; Ctrl+U attaches again only if `usage.open` is rebound.
- Open **Settings → Storage** or **Storage** in the command palette to set worktree cleanup, artifact and log retention for the selected environment, and to run cleanup now. With a project open, switch to that project to give it its own worktree rules. Saving a rule can start a cleanup on that server right away, the same as **Delete now**.
- Open **Settings → Diagnostics** or **Diagnostics** in the command palette to see the selected environment's live child processes, CPU and memory history, and trace failures and slow spans. Sending INT or KILL to a process takes a second press on the same row; a connection without maintain access sees why and no buttons. Resource history refreshes every 5 seconds only while the panel is open.
- Pick a theme for light and for dark in **Settings → Theme** or **Theme** in the command palette. **Armada** is the native look and stays the default. Custom themes published on this computer's server (`userdata/themes/<id>.json` under the profile, see [appearance](../user/appearance.md)) are listed too, without their custom CSS. Code, diff and terminal colors follow only light or dark.
- Move a conversation into its own window from the thread menu or with Ctrl+Shift+N (Cmd+Shift+N on macOS). Choose **Bring it back** in the original window or use the shortcut in the new window to return. Zoom in with Ctrl+=, out with Ctrl+-, or reset with Ctrl+0. Use Cmd on macOS. All windows share the zoom level and server.
- A bot in Armada is one ongoing chat for several projects that starts its work in separate threads. It uses only what a T3 Code server already has: a project folder with instructions, one pinned chat and a thread group. The server does not know about bots, which keeps every bot usable from the T3 Code apps. Keep it that way: add behavior to the bot's generated `AGENTS.md`, not to the server. To move freely between Armada and T3 Code, connect both to the same server. Do not point their servers at one data folder in turn, because the newer one upgrades the database and the older one then refuses it.
- `native/ios/build.sh` builds Armada for the iOS Simulator on a Mac with Xcode, rustup (targets `aarch64-apple-ios` and `aarch64-apple-ios-sim`) and python3. Add `device` for an iPhone build, which needs a signing team in Xcode. The Xcode project and Swift bindings are generated, so change `gen_project.py` and `native/core` instead. Pairing, the WebSocket and all state live in the Rust core `native/core`; the SwiftUI app only draws its snapshots. The app uses the ordinary server API and also works with a T3 Code server.
- In Armada, open **Connections** with Ctrl+Shift+L (Cmd+Shift+L on macOS). Use a T3 pairing link, an address and code, or an SSH target such as `user@host:2222` to add a server. SSH uses the system OpenSSH client and reads aliases from your SSH config. For local builds, `T3CODE_DEV_REMOTE_T3_SERVER_ENTRY_PATH` can point to the server entry on the remote machine. Switch back to **This computer** before disconnecting or forgetting the active server. Pairings use the OS keyring. With secure storage unavailable, changes to connections last only until the app closes. Set `RUNE_CREDENTIALS=memory` for an isolated test without keyring access.
- Under **This computer**, open **Settings** and choose **Network access**. Local network access uses HTTP on all IPv4 interfaces, so use it only on a trusted network. Tailscale Serve can share over HTTPS with your tailnet while keeping the listener on loopback. It needs a signed-in Tailscale client and HTTPS enabled on the tailnet. Save open files before applying a change. Armada and its server restart together.
- Open **Device access** from Settings or the command palette to pair a client, review permissions or revoke a session on the selected server. Copy the code before closing the dialog. A loopback link works only on this computer. A server with a network address also offers a QR code.
- Open **Providers** from Settings or with Ctrl+Alt+P (Cmd+Option+P on macOS). Changes apply to the selected server. New instances start disabled so you can choose their executable and environment before enabling them. For project-specific availability, choose **On**, **Off** or **Inherit**. Installation and sign-in options come from the driver on that server.
- Use **Open in** for the current workspace or Ctrl+Shift+E (Cmd+Shift+E on macOS) for the active file. Save edits before opening a file externally. In the picker, Ctrl+Enter (Cmd+Enter on macOS) repeats the last successful choice. Remote editors run here and connect over SSH to the destination shown in the picker.
- Use **Copy thread link** from the command palette to return to a conversation. Paste a link with Ctrl+Shift+U (Cmd+Shift+U on macOS). Review the destination and prompt before adding it to a draft. Use Undo to remove the addition. In packaged builds, the same dialog can register or remove the `armada://` handler. You can also open HTML and PDF files with Armada for a local preview.
- To preview a site inside an existing thread, use Ctrl+Shift+J (Cmd+Shift+J on macOS). Enter the address as seen by the selected server. The server runs Chromium on demand and streams the tab to connected clients. Clients with preview control can open tabs and take control. A read-only client can watch.
- `vp run dist:rune` builds an unsigned archive for this machine in `build/rune`. Extract the entire archive and run `Armada/armada` on Linux, `Armada/armada.exe` on Windows or `Armada.app` on macOS. The package includes Node, the T3 server, web client and resource monitor. Keep `runtime` beside the executable. On Linux it also builds a `.deb` with `dpkg-deb` and an AppImage with `appimagetool`, and fails naming whichever tool is missing from PATH after writing the rest. Both install the app as `/usr/lib/armada` (inside the AppImage under `usr/lib/armada`) with a `com.jakacos.armada` desktop entry for the launcher, `armada://` links and HTML and PDF files. The package requires at least the glibc version of the build machine. Packaged builds use `~/.armada` by default. Set `ARMADA_HOME` to an absolute directory to test with a separate profile. While that profile has no projects or threads of its own and `~/.t3/userdata` holds a T3 Code database, the welcome screen and command palette offer **Bring over T3 Code data**. It copies history, projects, settings, keybindings, attachments, workflows and saved sign-ins, and only reads `~/.t3`. T3 Connect and network access must be set up again. Choose **Open in browser** in Settings or the command palette to pair the web client with that server. During development, build the web client first with `vp run --filter t3 build` and launch without `VITE_DEV_SERVER_URL`.
- Packaged builds put a private `t3` launcher under the profile's `bin` directory. Use **Settings → Command line** on **This computer** to copy its path, install the command for your user or remove the link. If a different `t3` runs first on PATH, use the private launcher. On Unix, **Add to PATH** shows which shell startup file it will edit. Removing the command leaves that directory on PATH.
- To hot reload a trusted worktree in the desktop app you already have open, run `vp run dev:web` in that worktree and paste its **Local** URL into **View → Use Custom Frontend…**. This starts only Vite. The checkout needs the desktop frontend plugin in its Vite config and a compatible desktop bridge and server API. Leave T3 Connect settings unset to inherit the desktop build’s public configuration. See [custom frontends](../user/custom-frontends.md) for LAN and Tailscale setup, verification and recovery.
- Pass flags directly after the task name (e.g. `vp run dev --home-dir /tmp/t3code-dev`, `--browser`).
- **State and ports:** Linked worktrees default to `<worktree>/.t3/userdata` (outranking `T3CODE_HOME`) and seed on first start from a read-only snapshot of `~/.t3/userdata/statev2.sqlite` when it is at most 500 MiB (`--no-seed` or `T3CODE_DEV_SEED=0` skips; `vp run migrate-dev-db` refreshes manually). Plain clones and the main checkout default to `~/.t3/dev`. Never point a dev server at `~/.t3/userdata`. Read actual ports from `[dev-runner]` output (`T3CODE_PORT_OFFSET` / `T3CODE_DEV_INSTANCE` override).
- **Resource monitor:** First start builds `native/resource-monitor` via Cargo when missing; without Rust, dev starts without process telemetry.
- **Sharing:** `vp run dev --share` exposes the web port over Tailscale and prints a pairing URL. Add `--built` to serve `apps/web/dist` via `vp build --watch` (no HMR, faster over slow links). Never set `VITE_HTTP_URL` or `VITE_WS_URL` in dev—Vite proxies `/api` and `/ws` single-origin.
- **Startup profiling:** `vp run profile:startup` captures the first 20 s of Node processes under `.t3/startup-profiles/<timestamp>`.

### Measure history reads locally

Set `T3CODE_DEBUG_HISTORY_READS=1` in the **server process** environment and restart that server. For a managed service, put the line in `service.env` under its T3 home. Only the exact value `1` enables the probe. Unset it and restart to stop. Existing files remain on disk.

Each minute and on clean shutdown, the server appends one aggregate to `debug/history-reads.ndjson` next to the database, with up to three numbered backups at 4 MiB per file. The probe has no upload path. It keeps source thread IDs in memory for a batched read-only lookup. It writes no IDs, titles, search terms, commands, tool names or content.

- `requests` counts calls by route. `open` counts accepted client open signals and skips receipt replays and plain read marks. Windows, snapshots, history and work pages can load automatically.
- `groups` counts rows by route, item kind, source thread (root, fork or subagent), item age and thread inactivity. Both ages use last update time. Inherited rows count against their source. Tasks delegated from a linked environment count as subagents. If the thread changed after the first read in a group, inactivity is unknown.
- `outputs` counts command and tool rows with output present on detail requests, completed command subscriptions and exports. Completed command subscriptions include guest reads and count the text returned. Results can be clipped. Keep exports separate. Agent rows count after response limits, task result lookups count internal reads, and handoffs count selected rows before delivery.
- Check `droppedRows`, `lostIntervals`, missing time ranges and unknown groups before using a low count. The probe limits each batch to 4,096 distinct counter keys. It cannot see local cache hits, prove a person read an output, or establish that deletion is safe.

### Replay provider

`vp run dev` registers `Replay (dev)` ([dev-replay-agent.ts](../../apps/server/scripts/dev-replay-agent.ts)), a local ACP agent that streams recorded transcripts without calling a paid model. Add scenarios under `SCENARIOS` pointing at a generic ACP fixture (`registry_transcript.ndjson`) or a file in `apps/server/scripts/dev-replay`.

Subagents and background shells only exist on ACP v2. To see them, add another local ACP agent in Settings → Providers with command `node` and arguments `apps/server/scripts/dev-replay-agent.ts --acp-v2` (absolute path), then pick its `Subagents` or `Background shell` model.

### Reusable dev credential

Only use this on a hostname where you trust every service (browsers share cookies across ports on the same hostname). Generate one secret once and put it in the main checkout's gitignored `.env` (which `t3.json` links into worktrees):

```sh
openssl rand -hex 32
# Add to .env: T3CODE_DEV_AUTH_TOKEN=<value>
```

Restart `vp run dev --share` and open its printed pairing URL once per browser profile. Never commit or publish the token or startup URLs. Desktop and non-dev servers ignore it; see [environment auth](../internals/04_environment-auth.md#reusable-dev-credential).

## Checks

- `vp run check:changed` — CI's fast checks for your branch (format, lint, knip, i18n catalogs, lint and type check of the affected packages, nearby tests, and React Compiler coverage).
- Focused iteration: `vp test run <files>`, `vp run check <paths>`, `vp run knip:check`, `vp run lint:mobile`.
- `apps/web` uses real Chromium (`*.browser.test.{ts,tsx}`) for DOM/React tests (no jsdom) and Node for `*.test.ts`.
- `vp run check` is the one static check: format, lint, type errors and the Effect rules in Oxlint's type-aware pass, plus `astro check` for `apps/marketing`. Pass paths to check part of the workspace. It runs `effect-tsgo vp check`, the Effect build of Oxlint; stock `vp lint` and `vp check` reject the config's `effecttsgo` plugin. On Windows, open the workspace through WSL for VS Code's `.vscode/tsdk/tsgo`.

## Desktop artifacts

Unsigned local builds write to `release/`:

```sh
vp run dist:desktop:dmg
vp run dist:desktop:linux
vp run dist:desktop:win
# Linux ARM64: vp run dist:desktop:artifact --platform linux --target AppImage --arch arm64
```

Run `vp run dist:desktop:artifact --help` for `--arch`, `--signed`, and `--keep-stage`.

### Linux AppImage prerequisites

Build on Linux (the browser-secret helper links against `libsecret`). Install Rust stable (`rustup`), C/C++ build tools, `libsecret` dev headers, `pkg-config`, ImageMagick, and Electron runtime libs (`gtk3`, `nss`, `alsa`, `gbm`):

```sh
# Ubuntu 24.04 / Debian 13 (on 22.04/Debian 12 use libgtk-3-0 and libasound2)
sudo apt-get install build-essential libsecret-1-dev pkg-config imagemagick libgtk-3-0t64 libnss3 libasound2t64 libgbm1

# Fedora
sudo dnf install gcc gcc-c++ make libsecret-devel pkgconf-pkg-config ImageMagick gtk3 nss alsa-lib mesa-libgbm

# Arch
sudo pacman -S base-devel libsecret pkgconf imagemagick gtk3 nss alsa-lib mesa
```

### macOS DMG prerequisites

Install Xcode Command Line Tools (`xcode-select --install`) and Rust. For cross-arch/universal builds:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
```

### Windows installer prerequisites

Install Rust, Python 3, and Visual Studio Build Tools (**Desktop development with C++**, Windows SDK, MSVC build tools, Spectre-mitigated libraries), then add the Rust target:

```powershell
rustup target add x86_64-pc-windows-msvc   # or aarch64-pc-windows-msvc
```

WSL support also requires passing the Linux CLI archive via `--wsl-runtime`; see [release runbook](./03_release.md#windows-payload-topology-and-update-validation). For signing and macOS passkeys, see [release](./03_release.md) and [Connect setup](./02_connect-setup.md#desktop-passkeys).

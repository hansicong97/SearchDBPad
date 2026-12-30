# SearchDBPad

[简体中文](README.zh-CN.md)

SearchDBPad is a Windows x64 search client built with Rust, GPUI, DirectWrite and D3D11. The only product entry is [SearchDBPad.ps1](SearchDBPad.ps1). [Cargo.toml](native/gpui-preview/Cargo.toml) defines the source version, currently **1.0.2**. The [Tauri experiment](native/preview/README.md) stays in its own workspace.

Target engines include Elasticsearch 6–9, OpenSearch 1/2 and Solr 8/9. Start read-only. Use anonymous access or Basic. Use HTTPS for remote Basic. Remote HTTP requires explicit consent and anonymous access. Put /solr in the Solr base URL. See [compatibility and historical evidence](docs/COMPATIBILITY.md).

## Quick start

Extract the entire ZIP to a new directory and run searchdbpad-gpui.exe. It requires no Node, Rust or WebView2 runtime. Check release/windows/latest.json for the most recent local batch and SHA256SUMS.txt for hashes. Local builds are unsigned.

1. Choose New or Ctrl+N, select the engine and test the address. Save or connect temporarily. Ctrl+K opens the library.
2. Select a resource to browse 50 rows by default. Filters and sorting stay local to this tab and do not enter history. Columns remain available.
3. Open DSL or Solr parameters to copy the applied request to a new tab. Execute with Ctrl+Enter and stop with Esc. Use Ctrl+S for favorites and optional per-connection history. Expand a resource for its saved queries.
4. Alt+Home returns home. Ctrl+W closes the current tab. Alt+F opens resource fields. F1 opens appearance and help. AI is reserved.

[Version 1.0.0](docs/releases/v1.0.0.md) remembers the theme, toolbar icons, row density, field types and default page size across restarts. Reset restores all five defaults. Page size applies to new browse tabs.

Keep the profile under %LOCALAPPDATA%\SearchDBPad.Native. Never auto-scan old profiles. Use [import preview](native/desktop/README.md) on selected JSON copies for connections, folders, favorites, theme and supported workbench records. Confirm additions and re-enter credentials. Old stores stay separate. Backups omit passwords and results. Local undo cannot reverse server writes.

## What's new in 1.0.2

[Download for Windows x64](https://github.com/hansicong97/SearchDBPad/releases/tag/v1.0.2) · [Release notes](docs/releases/v1.0.2.md) · [Query and recovery plan](docs/plans/v1.0.2-query-recovery.md) · [Verification and limitations](docs/plans/v1.0.2-verification.md)

- Open an index or collection to see its rows. Expand Filters to edit. Collapsing it keeps your input and leaves the current result unchanged. Join up to four conditions with AND or OR. AND binds first. Check the parentheses in the summary before applying.
- For example, on the synthetic orders, choose `status`, enter `failed` and apply. Click an order ID and look for `reason` in record details. Switch to the original JSON for nested values.
- Retry repeats the submitted request. Apply runs the edited filters. After a failed change you can also rerun the last successful request. Each reads the service again. An incomplete response is available for inspection only.
- In Settings → Data browsing, choose the Solr match count preference for new Solr 9 browse tabs. The default follows the server. Prefer exact may cost more time. Allow approximate accepts a threshold and may still return an exact count. Solr 8 and standalone queries keep their existing behavior.

## What's new in 1.0.1

[Download for Windows x64](https://github.com/hansicong97/SearchDBPad/releases/tag/v1.0.1) · [Release notes](docs/releases/v1.0.1.md) · [Stability plan](docs/plans/v1.0.1-stability.md) · [Verification and limitations](docs/plans/v1.0.1-verification.md)

- Enter the protocol, host and port separately or paste an address into the host field. Use the arrow beside Save and connect for Save only. Saving alone or cancelling a new connection returns you to your previous tab. Check the host and port in the toolbar before browsing. Right-click a connection for settings, import/export or disconnect.
- Select a resource to browse its rows. If another query is running on that connection, the new browse tab waits for it to finish and uses your page size. Advanced queries still run manually.
- For Elasticsearch and OpenSearch, search for a field by name or type. Press Enter to apply the value as typed, including its case. To use a suggestion, click it or choose it with the arrow keys and Enter. Add a condition before choosing another field from the side panel. Solr uses q and fq.
- Click a sortable header or focus it with Tab and press Enter or Space to cycle through ascending, descending and unsorted. Use the Menu key for sort options. Browse tabs resubmit the applied filters. Query tabs sort the current page locally. On an idle browse grid, Esc keeps arrow keys and F2 available.
- Click a cell to select it or use the row gutter or trailing space to select the row. Ctrl+C copies the selection. Toggle record details and the bottom cell editor independently. On a cell, press Enter to view or F2 to edit an eligible field. Ctrl+S saves a draft in this tab only. Cancel the discard prompt when closing the tab or reconnecting to keep your edits. Drafts never write to the server.
- When restoring a .sdbpad backup to an empty library, preview the appearance changes and confirm or immediately undo them. Older backups preserve absent display preferences. A merge into a nonempty library keeps local appearance settings.

## Build and verify

Use PowerShell 7, stable Windows x64 Rust, a C/C++ toolchain and the Windows SDK. NSIS is required for the installer only. Use Node 22.22+ and npm 10+ for the command wrappers and contract tools. Direct PowerShell actions Build, Test, Start, Pack, Portable and Dist work independently of npm packages.

```powershell
npm ci                    # Install the V1 checker (TypeScript only)
npm run prepare:native    # Fetch locked crates once
npm run dev               # Build and launch the client
npm run build             # Build the Windows release executable
npm start                 # Verify the receipt and launch
npm run typecheck         # Validate V1 samples and negative cases
npm run test:native       # Test core, transport, desktop and GPUI
npm test                  # Run V1, Node and Rust suites
npm run pack              # Stage unpacked client and SHA-256
npm run dist:portable     # Build the portable ZIP
npm run dist:win          # Build ZIP and NSIS installer
```

[GPUI](native/gpui-preview/README.md) · [V8](docs/plans/2026-12-24-v8-native.md) · [Architecture](docs/ARCHITECTURE.md) · [Tests](tests/live/README.md)

MIT

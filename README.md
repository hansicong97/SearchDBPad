# SearchDBPad

[简体中文](README.zh-CN.md)

SearchDBPad is a Windows x64 search client built with Rust, GPUI, DirectWrite and D3D11. The only product entry is [SearchDBPad.ps1](SearchDBPad.ps1). [Cargo.toml](native/gpui-preview/Cargo.toml) defines the version, currently **1.0.0**. The [Tauri experiment](native/preview/README.md) stays in its own workspace.

Target engines include Elasticsearch 6–9, OpenSearch 1/2 and Solr 8/9. Start read-only. Use anonymous access or Basic. Use HTTPS for remote Basic. Remote HTTP requires explicit consent and anonymous access. Put /solr in the Solr base URL. See [compatibility and historical evidence](docs/COMPATIBILITY.md).

## Quick start

Extract the entire ZIP to a new directory and run searchdbpad-gpui.exe. It requires no Node, Rust or WebView2 runtime. Check release/windows/latest.json for the most recent local batch and SHA256SUMS.txt for hashes. Local builds are unsigned.

1. Choose New or Ctrl+N, select the engine and test the address. Save or connect temporarily. Ctrl+K opens the library.
2. Select a resource to browse 50 rows by default. Filters and sorting stay local to this tab and do not enter history. Columns remain available.
3. Open DSL or Solr parameters to copy the applied request to a new tab. Execute with Ctrl+Enter and stop with Esc. Use Ctrl+S for favorites and optional per-connection history. Expand a resource for its saved queries.
4. Alt+Home returns home. Ctrl+W closes the current tab. Alt+F opens resource fields. F1 opens appearance and help. AI is reserved.

[Version 1.0.0](docs/releases/v1.0.0.md) remembers the theme, toolbar icons, row density, field types and default page size across restarts. Reset restores all five defaults. Page size applies to new browse tabs.

Keep the profile under %LOCALAPPDATA%\SearchDBPad.Native. Never auto-scan old profiles. Use [import preview](native/desktop/README.md) on selected JSON copies for connections, folders, favorites, theme and supported workbench records. Confirm additions and re-enter credentials. Old stores stay separate. Backups omit passwords and results. Local undo cannot reverse server writes.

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

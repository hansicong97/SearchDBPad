# AGENTS.md

English is canonical. Keep [简体中文](AGENTS.zh-CN.md) synchronized.

SearchDBPad is a Windows x64 search client built with Rust, GPUI, DirectWrite and D3D11. The only product entry is [SearchDBPad.ps1](SearchDBPad.ps1). [Cargo.toml](native/gpui-preview/Cargo.toml) defines the version, currently **0.5.0-rc.2**. The [Tauri experiment](native/preview/README.md) stays in its own workspace.

Target engines include Elasticsearch 6–9, OpenSearch 1/2 and Solr 8/9. Start read-only. Use anonymous access or Basic. Use HTTPS for remote Basic. Remote HTTP requires explicit consent and anonymous access. Put /solr in the Solr base URL. See [compatibility and historical evidence](docs/COMPATIBILITY.md).

## Commands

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

## Working agreements

- Check git status and preserve unrelated edits. Read SEARCHDBPad_CLIENT_PLAN.md and the [current plan](docs/plans/2026-12-24-v8-native.md). For a versioned change read the matching ai-dev-steps/future-releases/ plan when present. State files and behavior before editing.
- Keep native/gpui-preview/ responsible for GPUI and native/desktop/ for account state, credentials, recovery and jobs. Place engine differences, authentication and capabilities in native/transport/. Keep desktop operations opt-in. Keep native/wire/v1/ and the core synchronized. Avoid speculative abstractions and unapproved dependencies.
- Preserve engine defaults for older connections without engineType. Redact passwords, keys, headers and server errors. Preserve cancellation, progress, cleanup and destructive confirmations. Never use personal data or live services as fixtures.
- After source changes run typecheck, npm test and build. Run pack for packaging changes. Verify desktop loading, empty, failure, success, cancellation, input, focus, themes and confirmation states manually. Test each target engine family with fixtures. Record live-server and clean-machine acceptance separately.
- Keep both READMEs, the version plan and verification notes current. Preserve historical releases. Report files, commands, results and gaps.

Keep the profile under %LOCALAPPDATA%\SearchDBPad.Native. Never auto-scan old profiles. Use [import preview](native/desktop/README.md) on selected JSON copies for connections, folders, favorites, theme and supported workbench records. Confirm additions and re-enter credentials. Old stores stay separate. Backups omit passwords and results. Local undo cannot reverse server writes.

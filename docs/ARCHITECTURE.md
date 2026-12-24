# SearchDBPad architecture

[SearchDBPad.ps1](../SearchDBPad.ps1) validates the Windows x64 toolchain, Cargo version, executable and SHA-256 receipt. The release executable uses the regular GPUI backend. The installer and portable package share the native account store.

- [GPUI](../native/gpui-preview/src/main.rs) owns windows, focus and tasks. Each workspace owns a session and query tabs. The [V8 view](../native/gpui-preview/src/view/desk.rs) uses the store for home metrics, folders and saved queries. Resources use a virtual list. Browsing builds a request from local controls. An independent editor receives the applied request without running it. Tab and request IDs protect against stale replies.
- [Desktop](../native/desktop/README.md) owns account state, draft recovery, credential handling, query transformations and transfers. Treat the server address and account as a credential boundary. Imports use explicit previews. Deleting a local object never cancels server-side work.
- [Transport](../native/transport/README.md) owns engine detection, version-specific requests, schema, capability checks, response limits and cancellation. Reads are the default. Desktop writes require explicit authorization, target validation and confirmation.
- [Core](../native/README.md) defines protocol and error invariants. [V1 types](../native/wire/v1/types.ts) validate synthetic protocol examples at development time. The product ships without a JavaScript execution environment.
- [Tauri](../native/preview/README.md) has independent tooling, CSS and lockfiles. Experimental builds, probes and fixtures are excluded from product packages.

[Operation inventory](../tests/gpui/operations-v041.json) maps 71 former operations to Rust source. The test guards their locations. It does not validate runtime behavior. See [verification](../tests/live/README.md).

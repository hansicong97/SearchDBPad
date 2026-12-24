# SearchDBPad native workspaces

The [N2 read-only transport](transport/README.md) and the [N3 Windows app](preview/README.md)
use the N1 library below. They have independent Cargo workspaces and lockfiles.
Run their own checks in addition to the core checks. The N3 preview uses
Tauri 2, Rust and Vue 3. See [desktop parity checks](../tests/native-ui/README.md)
and [phase two evidence](../docs/releases/2026-12-23-phase-two-workbench.md). Tauri retains independent build commands.

The [default Windows GPUI client](gpui-preview/README.md) uses
the same core plus opt-in desktop transport capabilities. Its [desktop
services](desktop/README.md) handle account-protected local state, recovery,
queries and streaming transfers. These are independent Cargo workspaces.
The [Windows verification record](../docs/releases/2026-12-24-gpui-rc2.md)
separates live backends, probe windows, production packages and machine checks.
[SearchDBPad.ps1](../SearchDBPad.ps1) builds in `.orca/windows/` and packages in `release/windows/`.
The comparative test suite keeps `.orca/gpui-rc2/` and `release/gpui-rc2/` separate.
Avoid reopening paused drafts in RC.1. RC.2 adds a confirmation and keeps edits.

## N1 core and ES 8 probe

`searchdbpad-core` is a standalone Rust 2021 library with no third-party
dependencies. The core has no transport, persistence, credential store or
Tauri command. The optional [ES 8 probe](probes/es8-readonly) is a separate
test binary with its own manifest and lockfile. The probe is excluded from the product.

## V1 contract

[The Rust boundary](crates/searchdbpad-core/src/wire.rs) works on decoded
JSON values. [The TypeScript contract](wire/v1/contract.ts) references the
local V1 structural types. Every message contains exactly `version` (the number
`1`), `kind` and `payload`. Unknown versions, commands and extra request
fields fail with `invalid_request`. The host must reject duplicate JSON
keys, enforce input size and depth limits before decoding, and supply the
trusted sender identity. The N2 transport supplies engine-specific query validation.

| Kind | Direction and payload |
| --- | --- |
| `capabilitiesRequest` | Client sends `connectionId`. |
| `capabilities` | Core returns the resolved connection, engine type, all 21 boolean flags and optional version features. |
| `query` | Client sends `connectionId`, `resourceName`, `requestSeq`, `queryLanguage` and a query object. |
| `queryResult` | Core echoes the validated target and sequence with `took`, `total`, `totalRelation` (`eq` or `gte`) and hits with optional IDs and sort values. |
| `cancel` | Client identifies a request by connection, optional resource and sequence within its own sender scope. Omission matches only an absent resource. |
| `cancelResult` | `cancelled` acknowledges a local match. Server task cancellation requires separate confirmation. |
| `error` | Core returns an enumerated operation, stable code and fixed public message. There is no raw error text, URL, stack or cause in the error type. |
| `connection` | Native metadata projection only. Basic auth derives `credentialRef` from the validated connection ID. Unauthenticated records use `null`. Clients cannot submit this message. |

- `PersistedConnectionMetadata::normalize` defaults a missing `engineType` to
  Elasticsearch. Unknown and blank engine names fail. A future store reader
  must distinguish missing from explicit null. Missing Basic credentials
  require re-entry. The lookup reference grants no access by itself.
- N1 accepts HTTP(S) base URLs with ASCII DNS names, IPv4 or bracketed IPv6
  and simple proxy paths. It rejects embedded credentials, query strings,
  fragments, escapes and dot segments. IDs use 1–128 ASCII letters, digits
  or `-_.:`. Resource names cannot contain path or query delimiters.
- `wire::decode` validates request structure. `QueryRequest::checked_query`
  also requires a matching connection, engine, auth scheme, query language
  and current `documentQuery` capability. The host owns request lifecycle
  and cancellation. Query and result contents can be sensitive.
- Sequences and counts are nonnegative JavaScript safe integers. Exact large
  identifiers use strings. Never round large numeric tokens before validation.
  The native boundary rejects non-finite and unsafe integer values.

## Offline verification

Run from the repository root with the existing project TypeScript installation
and a provisioned Rust toolchain with rustfmt and a working native linker.

```powershell
node native/wire/check.mjs
cargo fmt --manifest-path native/Cargo.toml --all -- --check
cargo check --manifest-path native/Cargo.toml --workspace --all-targets --offline
cargo build --manifest-path native/Cargo.toml --workspace --offline
cargo test --manifest-path native/Cargo.toml --workspace --offline
```

[The shared samples](wire/v1/samples.json) use synthetic data, fixed IDs and
zero placeholder timings. They cover ES, OpenSearch, Solr, exact and lower-bound
totals, an empty page, ordered filters and sort values, cancellation, credentials
and errors. Keep keys sorted and use two-space JSON indentation.

- The Rust snapshot test constructs the decoded requests, exercises the core
  and compares the projected values with the same JSON via `include_str!`.
  The small snapshot formatter is test-only.
- The TypeScript checker compiles the JSON as a literal in memory against
  the V1 and project types, checks five prohibited shapes and compares the
  error catalog, request identities and credential references. It emits no
  files. Run both checks after a contract change.

## Optional live comparison

The [probe](probes/es8-readonly/src/main.rs) uses `ureq` for bounded HTTP
and `serde_json` for fixture decoding. It connects only to IPv4 loopback,
disables proxies and redirects, checks the test cluster ID and major version,
then uses GET to read the catalog, mapping and sorted search. It accepts no
custom request bodies, credentials or remote host. Responses are restricted
to the synthetic inputs in the [shared case](probes/es8-readonly/case.json).
There is no general-purpose native IPC handler or production JSON decoder.

Build once with access to the locked crates, then run the isolated Windows
test described in [the live test guide](../tests/live/README.md).

```powershell
cargo build --manifest-path native/probes/es8-readonly/Cargo.toml --locked
cargo test --manifest-path native/probes/es8-readonly/Cargo.toml --locked --offline
```

## Historical N1 verification on Windows, 2026-12-22

The local GNU toolchain for `x86_64-pc-windows-gnu` compiled the core and
the probe. The 11 core tests and two probe tests passed. Rust and Electron
agreed on the ES 8.6.1 catalog, target mapping, query, document ID, source,
sort values, total and relation. Timings were excluded from comparison.
The TypeScript checker verified three engines, 21 capability flags and 14
error codes with TypeScript 5.9.3.

The Windows SDK and MSVC linker were unavailable in this environment.
WebView2 runtime files were present. No WebView or Tauri application was
started. Rust transport cancellation, TLS, authentication, general response
mapping and other live engines remain separate work.

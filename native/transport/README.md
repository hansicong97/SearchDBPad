# N2 read-only transport

`searchdbpad-transport` is an independent Cargo workspace. The Tauri preview
uses its library. The `transport-cli` binary is a local parity test driver
and stays out of both desktop packages. The library reuses the [N1
contracts](../README.md) and does not open any user profile or write files.

The default features and CLI use the read-only contract below. Only the
[GPUI candidate](../gpui-preview/README.md) and its [desktop services](../desktop/README.md)
opt into the additional Rust API described under [Desktop](#desktop). The
[Windows candidate checks](../../docs/releases/2026-12-24-gpui-rc2.md)
exercise the default CLI and the desktop build independently.

## Session and request boundaries

The host owns one `Session` per window. The preview has one main window.
Methods return `Result<serde_json::Value, serde_json::Value>` with a V1
`{version, kind, payload}` envelope on either branch.

| Method | Input | Successful reply |
| --- | --- | --- |
| `connect` | Raw string containing `{connectionId, engineType, url}` with optional paired `username`, `password` | `connected` with ID, engine, version, resource kind and 21 capability flags |
| `resources` | Connection ID | `resources` with ID and sorted resource names |
| `schema` | Connection ID and one resource name | `schema` with ID, target, field names and types, plus Solr `uniqueKey` when present |
| `query` | Raw V1 query envelope, as in the [ES case](../probes/es8-readonly/case.json) | N1 `queryResult` with identity, timings, totals, projected fields, optional ID and sort values |
| `cancel` | Raw V1 cancel envelope | N1 `cancelResult` for an exact active target and sequence |

Use a fresh connection ID for each connect attempt and a fresh sequence
for each run. A new connection attempt drops the previous session even if
the new probe fails. Only one query runs at a time. A matching cancellation
removes that request before waking its receiver. Dropping the HTTP future
interrupts the client request. A late response cannot replace cancellation
or clear a newer request. Server-side task termination is unverified.

The preview keeps Basic credentials with the immutable server instance in
memory. No proxy, redirect, arbitrary HTTP method, arbitrary request header
or TLS bypass is exposed. Use HTTPS with a trusted server certificate.
Plain HTTP is limited to `127.0.0.1`, `[::1]` and `localhost`. The connection
timeout is six seconds, the request timeout 30 seconds and the response
limit 8 MiB. The host parser caps a complete envelope at 264 KiB and depth
64. It rejects duplicate keys, lossy decimal operands and unsafe integer
tokens. Use strings for exact large IDs. Public errors include a stable
code, operation and fixed message. They omit response bodies and headers.
Query results themselves may contain sensitive data.

## Adapter scope

| Engine and target protocol | Probe and catalog | Read path |
| --- | --- | --- |
| Elasticsearch 6.x–9.x | Version number and `_cat/indices` | Typed or typeless Mapping, POST `_search`, numeric or object total |
| OpenSearch 1.x/2.x | Requires the OpenSearch distribution marker | Mapping and POST `_search` |
| Solr 8/9 | System info, Collections LIST for SolrCloud, Core STATUS for standalone | Schema and GET `select`, ordered `fq`, `uniqueKey`, partial totals |

Choose one concrete resource. The preview accepts alphanumeric characters,
periods, hyphens and underscores, with ASCII names for Solr. It excludes
wildcards, comma-separated names, ES routes starting with an underscore,
dot segments and path delimiters. Resource names are limited to 255 UTF-8
bytes. A missing Schema still permits a manual query. Without a confirmed
Solr unique key for the target the preview leaves hit IDs absent.

The read-only ES and OpenSearch subset supports `query`, `post_filter`,
`from`, `size`, `sort`, `search_after`, `_source`, `timeout`, `min_score`,
`terminate_after` and `track_total_hits` with an integer or `true`.
Aggregation views and other full-engine response details are outside N2.
Solr supports `q`, `fq`, `fl`, `df`, `sort`, `start` and `rows`. It rejects
local params and field-list transformers. Page size is at most 10,000.
Solr GET query parameters can appear in server access logs.

## Desktop

The optional `desktop` feature adds typed commands and capability checks.
It does not add an arbitrary HTTP path or a network listener. Each open
connection owns a session. It starts read-only. A write requires the current
endpoint and a live authorization for a prepared action. Changing session
or revoking access invalidates older grants. An account unable to enumerate
the catalog can still try an exact known target and stays read-only.

- Anonymous remote HTTP requires explicit confirmation per attempt. Remote
  Basic requires HTTPS. Session-scoped roots supplement the trust list.
  Changing the connection address drops the choice. Redirects stay disabled.
- Read targets can include ES or OpenSearch aliases, specific prefix patterns
  and lists. Writes require a concrete target. Solr retains its own
  Collection/Core, schema, unique-key, filter and commit contracts.
- `query_with_response` returns the V1 projection together with the original
  validated successful response. The original text stays outside V1. No
  headers or failure bodies are returned. The 8 MiB cap still applies.
  The desktop filter also accepts supported aggregation, field, highlighting
  and scoring options. The request is checked before dispatch. Unknown
  top-level options can be rejected. Without an exact total the UI displays
  a lower bound. Large response integers can be shown as text.
- Management, document version checks, task cancellation, cursor cleanup,
  bulk formats and version-specific routes are implemented under
  [src/desktop](src/desktop.rs). The GUI cannot invent a new operation.
  Test the default and enabled feature sets separately. See the
  [candidate matrix](../../docs/COMPATIBILITY.md).

## Windows checks

Use PowerShell 7 from the repository root. The local verification used
Rust 1.100.1 for `x86_64-pc-windows-gnu`, the Rust-provided linker and
MSYS2 MinGW64 GNU binutils 2.47-5. The environment below refers to ignored,
machine-local tool directories. On a separate machine provision equivalent
tools and place GNU `dlltool.exe` and `as.exe` on PATH. The LLVM dlltool
combination produced a startup access violation on the test machine.
Recompile affected dependencies in a fresh target directory after changing
toolchains.

```powershell
$env:RUSTUP_HOME = "$PWD\.orca\phase1-rust\rustup"
$env:CARGO_HOME = "$PWD\.orca\phase1-rust\cargo"
$env:Path = "$PWD\.orca\phase2-binutils\mingw64\bin;$env:CARGO_HOME\bin;$env:Path"
$manifest = 'native/transport/Cargo.toml'
cargo fmt --manifest-path $manifest --all -- --check
cargo build --manifest-path $manifest --locked
cargo check --manifest-path $manifest --all-targets --locked --offline
cargo test --manifest-path $manifest --locked --offline
cargo clippy --manifest-path $manifest --all-targets --locked --offline -- -D warnings
```

Tokio provides cancellation and the async runtime. Reqwest uses the OS TLS
backend. Serde and serde_json support strict input and wire conversion.
The integration tests need local TCP loopback even with offline Cargo.
They bind ephemeral IPv4 ports and use the shared V1 samples, including a
typed total for ES 6 and a concrete schema key for Solr.

The driver receives one envelope per stdin line. For `connect`,
`resources` and `schema`, place method inputs in the payload using
`connectionId` and `resourceName`. The other two commands take the N1
envelopes unchanged. It replies with one JSON line per command. A matched
stop produces both a cancel acknowledgement and a cancelled query error.
Keep the CLI local and use synthetic data. Loopback fixtures, live engine
checks and real desktop runs provide separate evidence.

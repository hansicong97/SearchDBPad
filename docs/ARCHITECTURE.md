# SearchDBPad architecture

SearchDBPad is a Windows-first Electron application during the staged native migration. The current renderer is a React 18 and Ant Design UI. The main process owns filesystem, network, persistence, and long-running jobs. `contextIsolation` remains enabled and `nodeIntegration` remains disabled.

The renderer calls a small typed preload bridge. IPC request and result contracts live in `src/shared/ipc.ts`; the bridge and main handlers must be updated together. Services in `src/main/services/` orchestrate product flows and resolve an engine-neutral `SearchEngineAdapter`. Engine-specific URL paths, authentication, response mapping, and compatibility rules remain below `src/main/adapters/<engine>/`.

Adapters publish a manifest with a protocol family, supported transfer formats, query languages, and capabilities. Services select operations through optional adapter methods and do not import Elasticsearch or Solr modules. Import and export file parsing and serialization are shared services; adapters receive parsed rows or generic document hits.

## Query workbench preview

The main process validates `queryWorkbench.load`, `.save`, `.previewCleanup` and `.configure`
and `queryHistory.list`, `.delete` and `.clear` via the typed preload bridge.
The isolated `query-workbench.json` store uses schema version 2. A draft
batch replaces all editors in one connection, owning resource, language
and editor kind. It preserves order, active tab and the separately editable
destination. History is filtered by connection, actual destination, language
and source. Clear requests include the IDs confirmed by the user. The
connection-wide cleanup preview returns only IDs and draft revision IDs.
Later records and drafts edited since the preview survive confirmation.

Drafts default to window memory. The renderer caches the latest group on
edit and coalesces opted-in full snapshots for 500 ms. Navigation and normal
window close dispatch any pending snapshot. Settings and explicit edits to
stored data commit atomically. A newer or malformed file blocks persistence
and still allows local editing. Draft text is never parsed for storage.
Failed writes stay dirty in the window and retry on remount. When a user
re-enables persistence, retained DSL tabs load before a replacement batch
can be sent. An edited form takes precedence over the retained form.

History defaults to summaries. Full bodies and local drafts each require
opt-in on the connection. Known credential patterns disable body storage,
including unfinished DSL, simple inputs and Solr filters. A sensitive
destination suppresses even the summary. The file is local
plaintext. Results, raw errors and credentials are excluded from history.
History writes are best effort and cannot change a query outcome. Rapid
transitions share one write after 100 ms idle, with a 500 ms maximum target
delay. Listing history, changing preferences, saving drafts, clearing data
or normal shutdown flushes pending changes. An abrupt process termination
may lose the last buffered transitions. Persisted running rows without an
active request are marked interrupted. Electron uses a single-instance lock
per user data directory so another process cannot interrupt a live entry.

The request registry binds one abort signal to one execution. The signal
terminates that execution's history even when a newer request reuses its
sequence. The renderer also checks the active connection, target, tab and
sequence before applying results. Opening history never runs a query.

A pending or failed capability probe suppresses workspace actions. The
main process verifies operation flags and blocks mutations until the latest
probe succeeds. A name or folder change preserves this state. A change to
the endpoint, credentials or engine invalidates the probe. Server identity
checks, optional operations and per-engine mapping remain inside the adapter
boundary. A saved Basic secret stays in the main process and can only be
reused with the same endpoint, engine and username.

## Jobs and native verification

Long-running imports and exports use a job id, progress events, and an `AbortSignal`. Temporary output is written before commit, cancellation closes streams and iterators, and terminal progress is emitted exactly once. Secrets are kept in the main process and are never included in logs or user-facing transport errors.

The [Rust core](../native/README.md) validates a versioned contract independently
of Electron. The optional ES 8 executable is confined to a fresh loopback
test fixture. Its HTTP and JSON libraries are isolated from the dependency-free
core and the desktop package. The [verification record](releases/2026-12-22-phase-one-query-workbench.md)
separates shared samples, live servers and window checks.

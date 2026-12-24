# Desktop services

The [GPUI client](../gpui-preview/README.md) owns a `Store` and a separate
[transport](../transport/README.md) `Session` for each open connection. The
desktop feature is compiled into this crate. The Tauri preview and the N2
comparison CLI keep the read-only transport. No Electron runtime, HTTP bridge,
WebView or locally listening application service is needed.

## Data and credentials

On Windows the app uses `%LOCALAPPDATA%\SearchDBPad.Native`. The ZIP and
installed copy share this account-specific library. A second process that
cannot acquire `library.lock`, an unreadable database or an unavailable
protection provider leads to a visible temporary session. The application
leaves the original file in place. Saving a revision validates the snapshot,
seals it, flushes a unique sibling file and replaces `library.secure`. The
writer serializes commits and discards completions older than its last save.

[Windows DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata)
protects the whole snapshot in the current user's context. Remembering a Basic
password requires a separate choice. Each password also has a separate
protected blob bound to its owning connection. The recovery archive uses a
third purpose. Anyone with code execution in the same Windows account may be
able to read its protected data. A user-selected document export contains
readable business data. Treat such files as sensitive.

- A profile can be renamed or moved. A change of engine, endpoint or account
  uses a separate identity. Credentials, open tabs and past queries stay with
  the original owner. The library holds up to 256 profiles and 256 folders.
- Drafts and history default to off per saved connection. History can store a
  summary or the submitted request. The draft can also retain an unfinished
  condition. Disabling collection keeps prior records until separately cleared.
  Resuming requires confirmation if drafts exist. An unused initial tab can
  give way to the saved set. Otherwise the active editor and current tabs stay
  in place. The store pairs equal tabs one at a time, then appends the missing
  copies in their prior order. It validates the entire set before changing
  the preference. Autosave maps each open tab to its own previous safe record.
  A blocked edit leaves that record intact. Exhausting a draft quota never
  evicts drafts from another connection. See [restart tests](tests/draft_resume.rs).
- The shared limits are 100 drafts / 2 MiB, 500 history entries / 10 MiB,
  500 favorites / 8 MiB and 32 MiB for the entire unsealed snapshot. A query
  body has a 256 KiB limit. Common secret markers and credentials in URLs are
  screened. This heuristic cannot classify all business data.
- The Windows certificate reader accepts one explicitly chosen public PEM
  certificate of at most 64 KiB. It decodes the certificate with
  [CryptStringToBinaryA](https://learn.microsoft.com/en-us/windows/win32/api/wincrypt/nf-wincrypt-cryptstringtobinarya)
  and shows the SHA-256 fingerprint computed by
  [CryptHashCertificate2](https://learn.microsoft.com/en-us/windows/win32/api/wincrypt/nf-wincrypt-crypthashcertificate2).
  Check this fingerprint independently. Approval adds a root to the endpoint's
  [client builder](https://docs.rs/reqwest/0.12.28/reqwest/struct.ClientBuilder.html#method.add_root_certificate)
  for this connection only. Host verification remains enabled. No Windows trust
  store changes, keys, certificate bundles or saved TLS exceptions are used.

## Copying settings and rolling back

Use the library import preview with explicitly selected **copies** of up to
four JSON files. This code never searches a user profile. A file is at most
16 MiB and the selection at most 24 MiB. The supported shapes are the
Electron `connections.json` and `dsl-favorites.json` stores, v2
`query-workbench.json` and a JSON export of the v1 `sdbp-theme` local storage
entry. The last value is optional. An Electron local storage database is not a
JSON export. Include the matching connection metadata for workbench records.
Check the target, additions, skipped duplicates and accounts requiring
password re-entry before confirming. Legacy secret values are never imported.

A separate `.sdbpad` backup contains connection metadata, folders, favorites
and settings. Including drafts and history is optional. Passwords, server
responses and live task handles are excluded. The archive is protected for
recovery under the original Windows account and machine. Keep the original
profile available. Select an archive by itself and review the proposed changes.
Restoration is additive. A stale preview is rejected and immediate undo requires
the library revision to remain unchanged. Previous clients cannot read changes made in this independent library. Neither switching binaries nor
undoing a local copy can undo server writes.

## Query and transfer behavior

- `query` builds editable simple filters, Solr parameters, pagination and
  typed favorite previews. A comparison uses up to 100 rows from each current
  page. Rank identity comes from the returned index and ID or from the Solr
  resource and its schema's unique key. Missing or duplicate identities leave
  the request and summary comparison available. Data and sort order can change.
- `query/response.rs` retains successful UTF-8 response text in its tab.
  A first expansion lazily indexes borrowed record spans. The raw JSON views
  preserve property order and numeric spelling while changing whitespace.
  Neither results nor pinned comparisons are part of the store.
- `transfer` streams JSON arrays and CSV. ES and OpenSearch also support
  NDJSON and bulk index/create pairs. Preview scans the input, retains the
  open file handle and samples at most ten rows within 128 KiB. A document
  is limited to 2 MiB. An import batch has at most 400 rows and a 3 MiB
  document budget. Review rejected row numbers before retrying.
- An export is capped at 10,000 rows. Publication flushes a unique sibling
  file and uses [MoveFileExW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-movefileexw)
  with write-through and no replacement. A destination created during a run
  is protected too. Failure and cancellation remove the pending file.
- Stopping a transfer ends client work. A prior batch, a replacement clear
  step or a request already accepted by the server can still take effect.
  Check the server before retrying. Cancelling an engine task has its own
  explicit request and status check.

## Verification

Use PowerShell 7 in the repository root with the project-local GNU toolchain
described in [the client build](../gpui-preview/windows.ps1).

```powershell
pwsh -NoProfile -File tests/gpui/checks.ps1 -Set Native
pwsh -NoProfile -File tests/gpui/matrix.ps1 -Set Service -WithCloud -Port 28410
node tests/gpui/verify-matrix.cjs --service
```

The first command runs formatting, tests, Clippy and the isolated acceptance
driver build. The next two need the authorized distributions described in
[the acceptance guide](../../docs/releases/2026-12-24-gpui-rc2.md).
`examples/accept.rs` checks a disposable server's random identity and
version before any mutation. Never use that driver with a live user endpoint.

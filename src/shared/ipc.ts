/**
 * Shared IPC channel definitions.
 *
 * Keep channel names and payload/result types in one place so main and preload
 * stay in sync. Phase 2 introduces the connection management surface;
 * phase 3 adds cluster info and index listing; phase 4 adds per-index
 * mapping/settings; phase 5 adds document search; phase 7 adds
 * document create / update / delete.
 *
 * Canonical IPC contracts are engine-neutral. Legacy `Es*` aliases remain
 * exported for source compatibility during the 0.4.x migration; new code
 * should use the generic names.
 */

import type {
  SearchAuthType,
  SearchConnection,
  SearchQueryInput,
  SearchEngineCapabilities,
  SearchEngineManifest,
  SearchEngineType,
  SearchResourceInfo,
  SearchQueryLanguage
} from './searchEngine'

/* ------------------------------------------------------------------ */
/* App-level channels (kept from phase 1 for future about/dialog use) */
/* ------------------------------------------------------------------ */

export const IpcChannels = {
  AppGetVersion: 'app:getVersion',
  AppGetPlatform: 'app:getPlatform',
  AppOpenSettingsEvent: 'app:openSettings',

  /* Connection management (phase 2) */
  ConnectionList: 'connection:list',
  ConnectionCreate: 'connection:create',
  ConnectionUpdate: 'connection:update',
  ConnectionDelete: 'connection:delete',
  ConnectionTest: 'connection:test',

  /* Connection folders (phase 15 UI update) */
  ConnectionFolderList: 'connection-folder:list',
  ConnectionFolderCreate: 'connection-folder:create',
  ConnectionFolderUpdate: 'connection-folder:update',
  ConnectionFolderDelete: 'connection-folder:delete',

  /* Cluster info and index list (phase 3) */
  ClusterInfo: 'cluster:info',
  ClusterHealth: 'cluster:health',
  IndexList: 'index:list',

  /* Index detail (phase 4) */
  IndexMapping: 'index:mapping',
  IndexSettings: 'index:settings',

  /* Index management (phase 13 version update) */
  IndexCreate: 'index:create',
  IndexDelete: 'index:delete',
  IndexClose: 'index:close',
  IndexOpen: 'index:open',
  IndexUpdateSettings: 'index:updateSettings',
  IndexUpdateMapping: 'index:updateMapping',

  /* Index maintenance (V0.3.12) */
  IndexRefresh: 'index:refresh',
  IndexFlush: 'index:flush',
  IndexForceMerge: 'index:forceMerge',
  IndexClearCache: 'index:clearCache',

  /* Alias management (V0.3.4 A-4) */
  AliasList: 'alias:list',
  AliasAdd: 'alias:add',
  AliasDelete: 'alias:delete',

  /* Shard management (V0.3.9 E-7) */
  ShardList: 'shard:list',
  ShardRelocate: 'shard:relocate',
  ShardCancelAllocation: 'shard:cancelAllocation',

  /* Index templates (V0.3.4 A-5) */
  IndexTemplateList: 'index-template:list',
  IndexTemplateGet: 'index-template:get',
  IndexTemplateCreate: 'index-template:create',
  IndexTemplateDelete: 'index-template:delete',

  /* DSL favorites (V0.3.5 B-4) */
  DslFavoriteList: 'dsl-favorite:list',
  DslFavoriteCreate: 'dsl-favorite:create',
  DslFavoriteUpdate: 'dsl-favorite:update',
  DslFavoriteDelete: 'dsl-favorite:delete',

  /* Query workbench persistence (A1) */
  QueryWorkbenchLoad: 'query-workbench:load',
  QueryWorkbenchSave: 'query-workbench:save',
  QueryWorkbenchPreviewCleanup: 'query-workbench:preview-cleanup',
  QueryWorkbenchConfigure: 'query-workbench:configure',
  QueryHistoryList: 'query-history:list',
  QueryHistoryDelete: 'query-history:delete',
  QueryHistoryClear: 'query-history:clear',

  /* Document search (phase 5) */
  DocumentSearch: 'document:search',

  /* Document CRUD (phase 7) */
  DocumentCreate: 'document:create',
  DocumentUpdate: 'document:update',
  DocumentDelete: 'document:delete',

  /* Document export (phase 8) */
  ExportExecute: 'export:execute',
  ExportCancel: 'export:cancel',
  ExportPickSavePath: 'export:pickSavePath',

  /* Document import (phase 9) */
  ImportPickFile: 'import:pickFile',
  ImportPreview: 'import:preview',
  ImportExecute: 'import:execute',
  ImportCancel: 'import:cancel',

  /* V0.3.7 B-3: long-running job progress events. The main process
   * uses `webContents.send` (not `ipcMain.handle`) to push these;
   * the renderer subscribes through `importDocs.onProgress` /
   * `exportDocs.onProgress`. */
  ImportProgressEvent: 'import:progress',
  ExportProgressEvent: 'export:progress',

  /* Search engine metadata and the V0.4.0 capability baseline */
  SearchEngineDetect: 'search-engine:detect',
  SearchEngineList: 'search-engine:list',
  SearchEngineCapabilities: 'search-engine:capabilities',
  ResourceList: 'resource:list',
  ResourceSchema: 'resource:schema',
  ResourceQuery: 'resource:query',
  RequestCancel: 'request:cancel',
  TaskExecute: 'task:execute',
  TaskStatus: 'task:status',
  TaskCancel: 'task:cancel'
} as const

export type IpcChannel = (typeof IpcChannels)[keyof typeof IpcChannels]

/* ------------------- App-level types (phase 1) ------------------- */

export interface AppVersionResult {
  version: string
  electron: string
  node: string
}

export interface AppPlatformResult {
  platform: NodeJS.Platform
  arch: string
}

/** Main-to-renderer notification from the native File > Settings menu. */
export interface AppOpenSettingsEvent {
  section: 'appearance'
}

/* ------------------- Connection types (phase 2) ------------------- */

/** Deprecated compatibility alias for the engine-neutral auth type. */
export type EsAuthType = SearchAuthType

/** Generic connection input. `engineType` remains optional while older
 *  renderer callers and saved Elasticsearch connections migrate. */
export interface SearchConnectionInput {
  id?: string
  name: string
  engineType?: SearchEngineType
  url: string
  authType: SearchAuthType
  username?: string
  password?: string
  folderId?: string | null
}

/** Deprecated compatibility alias for `SearchConnection`. */
export type EsConnection = SearchConnection

/** Deprecated compatibility alias for `SearchConnectionInput`. */
export type EsConnectionInput = SearchConnectionInput
export type { SearchConnection, SearchResourceInfo, SearchEngineCapabilities, SearchEngineManifest } from './searchEngine'

/** Generic names are the canonical API for new engine integrations. */

/** A user-defined folder for grouping connections in the sidebar.
 *  V0.3.9 E-4: folders may nest via `parentId`. `null` / `undefined`
 *  means top-level; any other value points at another folder's id.
 *  The renderer is responsible for refusing to set `parentId` to
 *  the folder's own id or any of its descendants (cycle check). */
export interface ConnectionFolder {
  id: string
  name: string
  /** V0.3.9 E-4: parent folder id for nesting. `null` / `undefined`
   *  means top-level. Older persisted folders without this field are
   *  backfilled to `null` on read. */
  parentId?: string | null
  createdAt: string
  updatedAt: string
}

/** Payload accepted by `connection-folder:create` / `:update`. */
export interface ConnectionFolderInput {
  id?: string
  name: string
  /** V0.3.9 E-4: optional parent folder id when creating a nested
   *  folder. Ignored on update to avoid silently moving folders —
   *  use the dedicated move API if/when it lands. */
  parentId?: string | null
}

/** Result of a `connection:test` call. */
export interface ConnectionTestResult {
  reachable: boolean
  clusterName?: string
  version?: string
  health?: 'green' | 'yellow' | 'red' | 'unknown'
  message?: string
}

/* ------------------- Cluster / index types (phase 3) ------------------- */

/** Single row from `GET /_cat/indices?format=json&bytes=b`. */
export interface EsIndexInfo {
  index: string
  health: 'green' | 'yellow' | 'red' | string
  status: 'open' | 'close' | string
  docsCount: number
  docsDeleted: number
  /** Store size in bytes. */
  storeSize: number
  pri: number
  rep: number
  uuid?: string
}

/** Result of `cluster:info` (root endpoint). */
export interface ClusterInfo {
  connectionId: string
  clusterName: string
  version: string
  /** ES distribution flavor, e.g. "default" or "docker". */
  distribution?: string
  /** Lucene version that backs the cluster. */
  luceneVersion?: string
}

/** Result of `cluster:health`. */
export interface ClusterHealth {
  connectionId: string
  status: 'green' | 'yellow' | 'red' | 'unknown'
  nodeCount: number
  activeShards?: number
  activePrimaryShards?: number
  unassignedShards?: number
}

/** Result of `index:list`. */
export interface IndexListResult {
  connectionId: string
  indices: EsIndexInfo[]
  indexCount: number
}

export interface SearchResourceListResult {
  connectionId: string
  resources: SearchResourceInfo[]
  resourceCount: number
}

export interface SearchEngineManifestListResult {
  manifests: SearchEngineManifest[]
}

export interface SearchEngineCapabilitiesResult {
  connectionId: string
  engineType: SearchEngineType
  capabilities: SearchEngineCapabilities
}

/** Common payload for cluster / index calls: just the connection to target. */
export interface ConnectionRef {
  connectionId: string
}

/* ------------------- Index detail types (phase 4) ------------------- */

/** Payload for `index:mapping` and `index:settings`. */
export interface IndexDetailRequest {
  connectionId: string
  index: string
}

/** Result of `index:mapping`. The `mapping` field is the raw JSON object
 *  returned by Elasticsearch, keyed by index name. */
export interface IndexMappingResult {
  connectionId: string
  index: string
  mapping: Record<string, unknown>
}

/** Result of `index:settings`. The `settings` field is the raw JSON object
 *  returned by Elasticsearch, keyed by index name. */
export interface IndexSettingsResult {
  connectionId: string
  index: string
  settings: Record<string, unknown>
}

/* ------------------- Index management types (phase 13) ------------------- */

/** Payload for `index:create`. Settings and mappings are optional:
 *  - both omitted → `PUT /{index}` creates an empty index with cluster
 *    defaults
 *  - settings only → body is `{ settings: {...} }`
 *  - mappings only → body is `{ mappings: {...} }`
 *  - both → body is `{ settings: {...}, mappings: {...} }` */
export interface IndexCreateRequest {
  connectionId: string
  index: string
  settings?: Record<string, unknown>
  mappings?: Record<string, unknown>
}

export interface IndexCreateResult {
  connectionId: string
  index: string
  acknowledged: boolean
}

/** Payload for `index:delete`. */
export interface IndexDeleteRequest {
  connectionId: string
  index: string
}

export interface IndexDeleteResult {
  connectionId: string
  index: string
  acknowledged: boolean
}

/* ------------------- Index lifecycle (V0.3.1 A-1) ------------------- */

/** Payload for `index:close` and `index:open`. Shares the
 *  `IndexDeleteRequest` shape — only the connection + target
 *  index are needed. */
export interface IndexLifecycleRequest {
  connectionId: string
  index: string
}

/** Ack-shaped result for `index:close` / `index:open`. Reuses the
 *  same fields as `IndexDeleteResult` so callers can use a single
 *  renderer-side branch for non-create index operations. */
export interface IndexLifecycleResult {
  connectionId: string
  index: string
  acknowledged: boolean
}

/* ------------------- Index settings update (V0.3.2 A-2) ------------------- */

/** Payload for `index:updateSettings`. `settings` is the raw object
 *  forwarded to `PUT /{index}/_settings` — typically `{
 *  index: { refresh_interval, number_of_replicas, ... } }`.
 *  Static settings (e.g. `number_of_shards`) will be rejected by
 *  Elasticsearch and surfaced as a server-side error. */
export interface IndexUpdateSettingsRequest {
  connectionId: string
  index: string
  settings: Record<string, unknown>
}

/** Ack-shaped result for `index:updateSettings`. */
export interface IndexUpdateSettingsResult {
  connectionId: string
  index: string
  acknowledged: boolean
}

/* ------------------- Index mapping update (V0.3.3 A-3) ------------------- */

/** Payload for `index:updateMapping`. Only field additions are
 *  supported in V0.3.3 — Elasticsearch rejects attempts to change
 *  the type of an existing field with `illegal_argument_exception`,
 *  which the renderer surfaces verbatim.
 *
 *  `mapping` is forwarded as the body of `PUT /{index}/_mapping`.
 *  For ES 6.x targets the adapter automatically wraps the body
 *  under `_doc` (see `versionCompat.ts`). */
export interface IndexUpdateMappingRequest {
  connectionId: string
  index: string
  mapping: Record<string, unknown>
}

/** Ack-shaped result for `index:updateMapping`. */
export interface IndexUpdateMappingResult {
  connectionId: string
  index: string
  acknowledged: boolean
}

/* ------------------- Index maintenance (V0.3.12) ------------------- */

/** `_refresh` / `_flush` / `_forcemerge` / `_cache/clear` 返回的分片计数。 */
export interface IndexMaintenanceShards {
  total: number
  successful: number
  failed: number
}

/** 四个维护操作共用的请求。`maxNumSegments` 只对 Force Merge 生效。 */
export interface IndexMaintenanceRequest {
  connectionId: string
  index: string
  maxNumSegments?: number
}

/** 维护操作结果。HTTP 成功时 `acknowledged` 为 true，并尽量带上 `_shards`。 */
export interface IndexMaintenanceResult {
  connectionId: string
  index: string
  acknowledged: boolean
  shards?: IndexMaintenanceShards
}

/* ------------------- Alias management (V0.3.4 A-4) ------------------- */

/** A single alias attached to an index. The `index` field lets the
 *  renderer group by target when the payload comes from
 *  `GET /_alias` (which keys the response by index name). */
export interface EsAliasInfo {
  /** The alias name, e.g. "logs-current". */
  alias: string
  /** The concrete index this alias currently points at. */
  index: string
}

/** Result of `alias:list`. The renderer groups by `index` for the
 *  per-index tab view and flattens for any cross-index list. */
export interface AliasListResult {
  connectionId: string
  aliases: EsAliasInfo[]
}

/** Payload for `alias:add` and `alias:delete`. */
export interface AliasModifyRequest {
  connectionId: string
  index: string
  alias: string
}

export interface AliasModifyResult {
  connectionId: string
  index: string
  alias: string
  acknowledged: boolean
}

/* ------------------- Index templates (V0.3.4 A-5) ------------------- */

/** A single template row. `legacy` distinguishes the ES ≤ 7.7
 *  `/ _template` path from the ES 7.8+ `/_index_template` path so
 *  the renderer can label them accurately. */
export interface EsIndexTemplateInfo {
  name: string
  legacy: boolean
}

/** Result of `index-template:list`. */
export interface IndexTemplateListResult {
  connectionId: string
  templates: EsIndexTemplateInfo[]
}

/** Payload for `index-template:get`. */
export interface IndexTemplateGetRequest {
  connectionId: string
  name: string
}

/** Body of a single template. Returned by `index-template:get` as
 *  the raw object the engine stores; passed to
 *  `index-template:create` as the body the engine should accept.
 *  We expose it as `Record<string, unknown>` because the shape
 *  diverges between legacy (`{ index_patterns, settings, mappings }`)
 *  and composable (`{ index_patterns, template: { settings, mappings } }`). */
export interface IndexTemplateGetResult {
  connectionId: string
  name: string
  legacy: boolean
  template: Record<string, unknown>
}

/** Payload for `index-template:create`. */
export interface IndexTemplateCreateRequest {
  connectionId: string
  name: string
  /** If omitted, the adapter decides legacy vs composable based on
   *  the cached server version. The renderer can override for
   *  advanced use cases. */
  legacy?: boolean
  template: Record<string, unknown>
}

export interface IndexTemplateModifyResult {
  connectionId: string
  name: string
  acknowledged: boolean
}

/** Payload for `index-template:delete`. */
export interface IndexTemplateDeleteRequest {
  connectionId: string
  name: string
  /** If omitted, the adapter tries both endpoints and lets the
   *  server pick. */
  legacy?: boolean
}

/* ------------------- Document search types (phase 5) ------------------- */

/** Payload for `document:search`. The `query` body is forwarded verbatim
 *  to `POST /{index}/_search`, so the caller controls `from`, `size`,
 *  `query`, `sort`, `aggs`, etc. */
export interface DocumentSearchRequest {
  connectionId: string
  index: string
  /**
   * Optional for compatibility with the pre-0.4.0 IPC shape.
   * The main process selects `elasticsearch-dsl` for Elasticsearch and
   * `solr` for Solr when callers omit this field.
   */
  queryLanguage?: SearchQueryLanguage
  query: Record<string, unknown>
}

/** Compatibility alias for the engine-neutral document-hit shape. */
export type DocumentHit = import('./searchEngine').SearchDocumentHit

/** Result of `document:search`. The `raw` field carries the full ES
 *  response so the DSL tab can show a raw-response view. */
export interface DocumentSearchResult {
  connectionId: string
  index: string
  /** Wall-clock time Elasticsearch spent on the query, in milliseconds. */
  took: number
  /** Number of matched documents. Folded from `hits.total.value`. */
  total: number
  /** ES 7+ reports total as `{ value, relation }`. `eq` means exact,
   *  `gte` means the count was capped (track_total_hits). */
  totalRelation: 'eq' | 'gte'
  hits: DocumentHit[]
  /** The unparsed ES response, for the optional raw-response view. */
  raw: unknown
}

/* ------------------- Document CRUD types (phase 7) ------------------- */

/** Payload for `document:create` and `document:update`. The `id` is
 *  optional for create (omitted → `POST /{index}/_doc`, ES auto-generates
 *  one); required for update. */
export interface DocumentWriteRequest {
  commitPolicy?: import('./searchEngine').CommitPolicy
  connectionId: string
  index: string
  /** Required for update, optional for create. */
  id?: string
  /** The document fields body. Elasticsearch still serializes this as `_source`. */
  source: Record<string, unknown>
}

/** Result of `document:create` / `document:update`. */
export interface DocumentWriteResult {
  connectionId: string
  index: string
  id: string
  /** ES returns `created` for first-time writes and `updated` when the
   *  same `_id` already existed (PUT semantics on the same doc). */
  result: 'created' | 'updated'
  version: number
}

/** Payload for `document:delete`. */
export interface DocumentDeleteRequest {
  commitPolicy?: import('./searchEngine').CommitPolicy
  connectionId: string
  index: string
  id: string
}

/** Result of `document:delete`. */
export interface DocumentDeleteResult {
  connectionId: string
  index: string
  id: string
  result: 'deleted' | 'not_found'
  version: number
}

/* ------------------- Export types (phase 8) ------------------- */

export type ExportFormat = 'json' | 'ndjson' | 'csv'

/** Payload for `export:execute`. The main process opens the save dialog,
 *  resolves `outputPath`, fetches up to `maxRows` docs from `index` (using
 *  `match_all` if `query` is omitted), converts them to the chosen
 *  format, writes the file, and returns the path + row count. */
export interface ExportRequest {
  queryLanguage?: import('./searchEngine').SearchQueryLanguage
  connectionId: string
  index: string
  format: ExportFormat
  outputPath: string
  /** Hard cap is enforced server-side at 10000 (ES `index.max_result_window`
   *  default). The renderer is expected to clamp the user input. */
  maxRows: number
  /** Optional DSL body. Omitted → `match_all`. */
  query?: Record<string, unknown>
}

/** Hard cap on exported rows. Matches ES default `index.max_result_window`,
 *  so a single `_search` with `size: MAX_EXPORT_ROWS` works without
 *  raising the cluster setting. */
export const MAX_EXPORT_ROWS = 10000

/** Result of `export:execute`. */
export interface ExportResult {
  /** V0.3.7 B-3: job id used to correlate the result with the
   *  progress events the main process pushed while the export
   *  was running. The renderer uses it to drop late events that
   *  arrive after the user already started a new job. */
  jobId: string
  connectionId: string
  index: string
  format: ExportFormat
  outputPath: string
  rows: number
  bytes: number
}

/** Payload for `export:cancel`. V0.3.11 G-2: cooperative stop for
 *  a running export job. The main process records the job id and the
 *  running service observes it at the next safe checkpoint. */
export interface ExportCancelRequest {
  jobId: string
}

export interface ExportCancelResult {
  jobId: string
  cancelled: boolean
}

/** Payload for `export:pickSavePath`. Opens the OS save dialog and
 *  returns the chosen path (or `null` if the user cancelled). */
export interface ExportPickPathRequest {
  index: string
  format: ExportFormat
}

export interface ExportPickPathResult {
  outputPath: string | null
}

/* ------------------- Import types (phase 9 + 13) ------------------- */

/** Format of the source file. `auto` is only accepted by
 *  `import:preview` / `import:execute`; `import:pickFile` returns the
 *  inferred (non-`auto`) format. */
export type ImportFormat = 'auto' | 'json' | 'ndjson' | 'csv'

/** How to write the imported rows to the target index.
 *  - `append`  → keep existing docs, write the new ones (may overwrite
 *    same-_id docs).
 *  - `replace` → first run `POST /{index}/_delete_by_query` to wipe
 *    existing docs, then write the new ones. The mapping / settings
 *    of the index are preserved. */
export type ImportMode = 'append' | 'replace'

/** Payload for `import:pickFile`. Opens the OS open dialog and returns
 *  the chosen file path plus the format inferred from the extension.
 *  V0.3.10 F-2: `format` is an OPTIONAL hint — when omitted the
 *  native dialog opens with "all supported files" pre-selected so the
 *  user does not have to switch filters to pick CSV / NDJSON. When
 *  provided it pre-selects the matching single-format filter as a
 *  convenience. The returned format is the resolved one and is never
 *  `'auto'`. */
export interface ImportPickFileRequest {
  /** V0.3.10 F-2: optional pre-select hint. When omitted the dialog
   *  defaults to the "all supported files" filter. */
  format?: Exclude<ImportFormat, 'auto'>
}

export interface ImportPickFileResult {
  filePath: string | null
  /** Format inferred from the file extension. The renderer may override
   *  this if the user picks a different format. Never `'auto'`. */
  format: Exclude<ImportFormat, 'auto'> | null
}

/** Payload for `import:preview`. Parses up to `maxRows` rows from the
 *  file and returns the rows + an estimated total + a list of warnings
 *  (e.g. "looks like NDJSON but extension is .json"). The renderer uses
 *  this to populate the preview table. */
export interface ImportPreviewRequest {
  /** Select the adapter's native document format, matching execution. Omitted
   * by older callers defaults to Elasticsearch document envelopes. */
  connectionId?: string
  filePath: string
  format: ImportFormat
  maxRows: number
}

export interface ImportPreviewRow {
  /** Optional — only present when the source row carries an `_id`
   *  (JSON array with `_id` keys, NDJSON Bulk format). */
  id?: string
  /** The `_source`-equivalent body. Always present. */
  source: Record<string, unknown>
  /** Original raw text for the row, for failure reporting. */
  raw?: string
}

export interface ImportPreviewResult {
  format: ImportFormat
  /** Estimated total number of rows in the file. For NDJSON / CSV this
   *  is the line count; for JSON arrays this is `array.length`. The
   *  count is "estimated" because the parser does not need to fully
   *  materialize every row to compute it. */
  totalRows: number
  rows: ImportPreviewRow[]
  warnings: string[]
}

/** Payload for `import:execute`. The main process parses the file, sends
 *  `client.bulk` calls in batches of `BULK_BATCH_SIZE`, and returns the
 *  aggregated result. `mode=replace` triggers a
 *  `POST /{index}/_delete_by_query` before the bulk; the index itself
 *  is not dropped. `format='auto'` is resolved from the file extension
 *  on the main side. */
export interface ImportExecuteRequest {
  commitPolicy?: import('./searchEngine').CommitPolicy
  connectionId: string
  index: string
  filePath: string
  format: ImportFormat
  mode: ImportMode
}

export interface ImportFailure {
  /** 0-based row index in the source file. */
  line: number
  /** Optional `_id` from the row, if known. */
  id?: string
  /** Safe actionable failure message; never a raw server error reason. */
  error: string
  /** Original raw text, truncated to 500 chars for display. */
  raw?: string
}

export interface ImportExecuteResult {
  /** V0.3.7 B-3: job id used to correlate the result with the
   *  progress events the main process pushed while the import
   *  was running. */
  jobId: string
  connectionId: string
  index: string
  format: ImportFormat
  total: number
  success: number
  failed: number
  /** First N failures (capped server-side at e.g. 20). */
  failures: ImportFailure[]
}

/** Payload for `import:cancel`. V0.3.11 G-1: cooperative stop for
 *  a running import job. */
export interface ImportCancelRequest {
  jobId: string
}

export interface ImportCancelResult {
  jobId: string
  cancelled: boolean
}

/* ------------------- Job progress (V0.3.7 B-3) ------------------- */

/** Coarse stage a long-running import job is currently in. The
 *  renderer uses these for the human-readable label and the icon
 *  shown next to the progress bar. */
export type ImportStage =
  | 'reading' /* reading the source file from disk */
  | 'parsing' /* parsing rows out of the file (JSON / NDJSON / CSV) */
  | 'clearing' /* `_delete_by_query` (replace mode only) */
  | 'writing' /* `POST /_bulk` batches */
  | 'completed' /* job finished successfully */
  | 'cancelled' /* stopped by the user */
  | 'failed' /* job aborted with an error */

/** A single progress update for an import job. Pushed from the
 *  main process to the renderer over the `import:progress` channel.
 *  The renderer filters by `jobId` so out-of-order or stale events
 *  from a previous job are dropped.
 *
 *  Field invariants:
 *   - `stage` is the current stage; `completed` / `failed` carry a
 *     final `message`.
 *   - `percent` is 0..100 once `total` is known, `null` otherwise
 *     (e.g. during `reading` we don't yet know how many rows the
 *     file contains).
 *   - `total` is null until parsing finishes; for `writing` it is
 *     the row count the parser produced.
 *   - `processed` mirrors `total` once writing finishes a batch.
 *   - `success` / `failed` are cumulative counters across batches. */
export interface ImportProgress {
  jobId: string
  stage: ImportStage
  percent: number | null
  total: number | null
  processed: number | null
  success: number
  failed: number
  /** Only set on `completed` / `failed`. */
  message?: string
}

export type ExportStage =
  | 'querying' /* `POST /{index}/_search` to fetch hits */
  | 'writing' /* serialize + write to disk */
  | 'completed'
  | 'cancelled'
  | 'failed'

/** A single progress update for an export job. Pushed from the main
 *  process to the renderer over the `export:progress` channel.
 *  Same jobId-scoped filtering rules as `ImportProgress`. */
export interface ExportProgress {
  jobId: string
  stage: ExportStage
  percent: number | null
  /** Docs fetched so far. null until querying finishes. */
  total: number | null
  /** Bytes written so far. null until writing starts. */
  bytes: number | null
  message?: string
}

/* ------------------- DSL favorites (V0.3.5 B-4) ------------------- */

/** A persisted favorite DSL query. `dsl` is stored as a raw JSON
 *  string so the renderer can re-parse it with the same formatting
 *  the user originally typed; we don't try to canonicalize the
 *  object. `indexName` is a free-form label — the favorite itself
 *  is global and can be applied to any index the user picks at
 *  load time. An empty string means "no specific index". */
export interface DslFavorite {
  id: string
  name: string
  indexName: string
  dsl: string
  createdAt: string
  updatedAt: string
}

/** Payload for `dsl-favorite:create` and `dsl-favorite:update`.
 *  `id` is required for update, omitted for create. The service
 *  layer validates `name` and the JSON content of `dsl` — invalid
 *  input surfaces as a 4xx-shaped error envelope rather than a
 *  half-written record. */
export interface DslFavoriteInput {
  id?: string
  name: string
  indexName: string
  dsl: string
}

/* ------------------- Shard management types (V0.3.9 E-7) ------------------- */

/** Single shard row from `GET /_cat/shards/{index}?format=json&bytes=b`.
 *  Field names mirror what `_cat/shards` reports — they are taken
 *  verbatim so the renderer can label columns the same way ES does. */
export interface ShardInfo {
  /** Shard index (0-based). */
  shard: string
  /** Either "p" for primary or "r" for replica. */
  prirep: 'p' | 'r' | string
  /** Current shard state, e.g. STARTED / UNASSIGNED / RELOCATING /
   *  INITIALIZING. Other values are passed through unchanged. */
  state: string
  /** Number of docs in the shard. */
  docs: string
  /** Store size of the shard, as a human-readable string from ES. */
  store: string
  /** IP of the node that hosts the shard; empty when UNASSIGNED. */
  ip: string
  /** Node name (or empty when UNASSIGNED). */
  node: string
  /** Unassigned reason for UNASSIGNED shards, otherwise empty. */
  unassignedReason?: string
  /** Current allocation id (newer ES versions only). */
  completionPercent?: string
}

export interface ShardListResult {
  connectionId: string
  index: string
  shards: ShardInfo[]
}

/** Payload for `shard:relocate`. Uses a `move` reroute command —
 *  `fromNode` and `toNode` are required; `index` + `shard` identify
 *  the shard being moved. The renderer is expected to fill in all
 *  four fields. */
export interface ShardRelocateRequest {
  connectionId: string
  index: string
  shard: string
  fromNode: string
  toNode: string
}

/** Payload for `shard:cancelAllocation`. Uses a `cancel` reroute
 *  command on a shard that is currently unassigned (replica that
 *  has not been allocated yet). */
export interface ShardCancelRequest {
  connectionId: string
  index: string
  shard: string
  node: string
  /** When `true`, allow the primary shard to be cancelled (cancels
   *  the primary shard from being allocated in case of a
   *  reassignment). Defaults to false to match ES' default. */
  allowPrimary?: boolean
}

/** Result of `shard:relocate` and `shard:cancelAllocation`. ES
 *  always returns `acknowledged: true` on a successful reroute. */
export interface ShardRerouteResult {
  connectionId: string
  index: string
  shard: string
  acknowledged: boolean
}

/* ------------------- Generic response envelope ------------------- */

export interface ApiResponse<T> {
  success: boolean
  data?: T
  error?: {
    message: string
    detail?: unknown
    code?: string
    operation?: string
  }
}

/* ------------------- Query workbench persistence (A1) ------------------- */

/** The on-disk format is deliberately versioned independently from the app
 * version. A future renderer or Rust core can migrate this contract without
 * changing the meaning of an existing connection or favorite. */
export const QUERY_WORKBENCH_SCHEMA_VERSION = 2 as const
export const QUERY_HISTORY_MAX_ENTRIES = 500
export const QUERY_DRAFT_MAX_ENTRIES = 100
export const QUERY_HISTORY_MAX_BYTES = 10 * 1024 * 1024
export const QUERY_DRAFT_MAX_BYTES = 2 * 1024 * 1024
export const QUERY_MAX_ENTRY_BYTES = 256 * 1024

export type QueryDraftKind = 'dsl' | 'simple' | 'solr'
export type QueryHistorySource = 'dsl' | 'simple'
export type QueryHistoryStatus =
  | 'running'
  | 'success'
  | 'failed'
  | 'cancelled'
  | 'interrupted'

/** A Solr form is kept as strings because the editor must restore exactly
 * what the user typed. Numeric validation happens when the user executes. */
export interface SolrQueryDraftForm {
  q: string
  fq: string[]
  sort: string
  start: string
  rows: string
}

export const SIMPLE_QUERY_OPERATORS = ['term', 'match', 'gt', 'gte', 'lt', 'lte', 'exists'] as const
export type SimpleQueryOperator = (typeof SIMPLE_QUERY_OPERATORS)[number]

/** ES/OpenSearch simple-query values are also kept as editor strings. */
export interface SimpleQueryDraftForm {
  field: string
  operator: SimpleQueryOperator
  value: string
}

export type QueryDraftForm = SolrQueryDraftForm | SimpleQueryDraftForm

export interface QueryDraftContext {
  connectionId: string
  /** Resource that owns the tabs, independent of the editable query target. */
  resourceName: string
  queryLanguage: SearchQueryLanguage
  kind: QueryDraftKind
}

/** Exact editor text may be incomplete JSON. Never use the draft as an
 * executable request without validating it again. */
export interface QueryEditorState {
  id: string
  title: string
  targetName?: string
  dsl?: string
  form?: QueryDraftForm
  active: boolean
}

export interface QueryDraft extends QueryDraftContext, QueryEditorState {
  schemaVersion: typeof QUERY_WORKBENCH_SCHEMA_VERSION
  /** Set by the main process on every save. Older rows have no revision. */
  revision?: string
  position: number
  createdAt: string
  updatedAt: string
}

export interface QueryPreferences {
  connectionId: string
  persistDrafts: boolean
  history: 'off' | 'summary' | 'full'
}

export interface QueryCleanupRequest {
  connectionId: string
}

/** Identifiers only. Draft revisions protect edits made while confirming. */
export interface QueryCleanupSnapshot extends QueryCleanupRequest {
  drafts: { id: string; revision: string }[]
  historyIds: string[]
}

export interface QueryConfigureRequest extends QueryPreferences {
  /** Explicit confirmation to remove previously stored data for this connection. */
  removeDrafts?: boolean
  removeHistory?: boolean
  cleanup?: QueryCleanupSnapshot
}

export interface QueryWorkbenchSnapshot {
  preferences: QueryPreferences
  drafts: QueryDraft[]
}

/** Replace one editor group atomically. Array order is tab order. */
export interface QueryDraftBatch extends QueryDraftContext {
  editors: QueryEditorState[]
}

export interface QueryDraftSaveResult {
  saved: number
  omitted: number
  evicted: number
}

/** Renderer metadata stripped before passing the query to an adapter. */
export interface QueryHistoryCapture {
  record: boolean
  source: QueryHistorySource
  title?: string
  form?: QueryDraftForm
  dsl?: string
}

export interface QueryHistoryEntry {
  schemaVersion: typeof QUERY_WORKBENCH_SCHEMA_VERSION
  id: string
  connectionId: string
  resourceName: string
  queryLanguage: SearchQueryLanguage
  source: QueryHistorySource
  title?: string
  /** Optional replay data is absent in summary mode and for sensitive entries. */
  form?: QueryDraftForm
  dsl?: string
  query: Record<string, unknown>
  startedAt: string
  finishedAt?: string
  status: QueryHistoryStatus
  clientDurationMs?: number
  serverTook?: number
  total?: number
  totalRelation?: 'eq' | 'gte'
  errorCode?: string
  /** True for summary-only, sensitive or oversized queries. */
  queryOmitted?: boolean
}

export interface QueryHistoryListRequest {
  connectionId: string
  resourceName: string
  queryLanguage: SearchQueryLanguage
  source: QueryHistorySource
}

export interface QueryHistoryDeleteRequest extends QueryHistoryListRequest {
  id: string
}

/** Clear exactly the records displayed at confirmation, never late arrivals. */
export interface QueryHistoryClearRequest extends QueryHistoryListRequest {
  ids: string[]
}

export interface QueryHistoryClearResult {
  removed: number
}

export interface QueryWorkbenchStoreData {
  schemaVersion: typeof QUERY_WORKBENCH_SCHEMA_VERSION
  preferences: QueryPreferences[]
  drafts: QueryDraft[]
  history: QueryHistoryEntry[]
}

export interface ResourceRequest { connectionId: string; resourceName: string; requestSeq?: number }
export interface SearchQueryRequest extends Omit<SearchQueryInput, 'signal'> {
  connectionId: string
  history?: QueryHistoryCapture
}
export interface RequestCancelRequest { connectionId: string; resourceName?: string; requestSeq: number }
export type TaskOperation = 'reindex' | 'updateByQuery' | 'deleteByQuery'
export interface EngineTaskRequest { connectionId: string; resourceName: string; operation: TaskOperation; body: Record<string, unknown> }
export interface EngineTaskRef { connectionId: string; taskId: string }
export interface EngineTaskResult { connectionId: string; taskId: string; completed: boolean; cancelled?: boolean; response?: unknown; error?: string }

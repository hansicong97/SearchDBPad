/** Workbench data lives separately from connection and favorite files. Only
 * the main process reads it. One assignment commits a whole validated change. */
import Store from 'electron-store'
import { statSync } from 'node:fs'
import type {
  QueryDraft, QueryDraftContext, QueryHistoryEntry, QueryHistoryListRequest,
  QueryPreferences, QueryWorkbenchStoreData
} from '../../shared/ipc'
import {
  QUERY_DRAFT_MAX_BYTES, QUERY_DRAFT_MAX_ENTRIES, QUERY_HISTORY_MAX_BYTES,
  QUERY_HISTORY_MAX_ENTRIES, QUERY_MAX_ENTRY_BYTES, QUERY_WORKBENCH_SCHEMA_VERSION
} from '../../shared/ipc'
import { containsCredential, isSensitive, jsonBytes, readEditorForm } from './queryContent'

let store: Store<Record<string, unknown>> | undefined
const active = new Set<string>()
const version = QUERY_WORKBENCH_SCHEMA_VERSION
let buffered: { data: QueryWorkbenchStoreData; stamp: string; since: number } | undefined
let timer: ReturnType<typeof setTimeout> | undefined

function persistence(): Store<Record<string, unknown>> {
  // No Electron profile access when importing the resource IPC handlers.
  return store ??= new Store({
    name: 'query-workbench',
    clearInvalidConfig: false,
    // conf otherwise coerces null and [] into empty settings, overwriting
    // the actual file on the next successful query.
    deserialize: text => {
      const value: unknown = JSON.parse(text)
      if (!record(value)) invalid()
      return value
    }
  })
}

function fileStamp(): string {
  const file = persistence().path
  const stat = file && statSync(file, { bigint: true, throwIfNoEntry: false })
  return stat ? [stat.ino, stat.mtimeNs, stat.size].join('/') : 'absent'
}

function discardBuffer(): void {
  clearTimeout(timer)
  buffered = undefined
}

function checkStamp(): void {
  if (buffered && buffered.stamp !== fileStamp()) {
    // Never replace a file changed externally while a write was pending.
    discardBuffer()
    throw new Error('Workbench changed outside the current session')
  }
}

function record(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === 'object' && !Array.isArray(value)
}

function identifier(value: unknown): value is string {
  return typeof value === 'string' && !!value.trim() && !/[\x00-\x1f\x7f]/.test(value)
}

function invalid(): never {
  throw new Error('Unsupported or invalid query workbench data')
}

function validateRowVersion(item: Record<string, unknown>, legacy: boolean): void {
  const v = item.schemaVersion
  if (v === version || (legacy && (v === undefined || v === 0 || v === 1))) return
  invalid()
}

function context(raw: Record<string, unknown>, legacy: boolean) {
  const { connectionId } = raw
  const resourceName = raw.resourceName ?? (legacy ? raw.indexName : undefined)
  if (!identifier(connectionId) || !identifier(resourceName)) invalid()
  const queryLanguage = raw.queryLanguage ?? (legacy ? (raw.engineType === 'solr' ? 'solr' : 'elasticsearch-dsl') : undefined)
  if (queryLanguage !== 'solr' && queryLanguage !== 'elasticsearch-dsl') invalid()
  return { connectionId, resourceName, queryLanguage } as const
}

function readDraft(item: unknown, index: number, legacy: boolean, now: string): QueryDraft | null {
  if (!record(item)) invalid()
  validateRowVersion(item, legacy)
  if ((!legacy || item.active !== undefined) && typeof item.active !== 'boolean') invalid()
  if ((!legacy || item.position !== undefined) && (!Number.isSafeInteger(item.position) || Number(item.position) < 0)) invalid()
  if ((!legacy || item.title !== undefined) && (!identifier(item.title) || item.title.length > 128)) invalid()
  if (item.targetName !== undefined && typeof item.targetName !== 'string') invalid()
  if (item.revision !== undefined && (typeof item.revision !== 'string' || !/^[a-f0-9-]{36}$/i.test(item.revision))) invalid()
  const ctx = context(item, legacy)
  const solr = ctx.queryLanguage === 'solr'
  const kind = item.kind ?? (legacy ? (solr ? 'solr' : 'dsl') : undefined)
  if (kind !== 'dsl' && kind !== 'simple' && kind !== 'solr' || (kind === 'solr') !== solr) invalid()
  const id = item.id ?? (legacy ? 'legacy-draft-' + index : undefined)
  if (!identifier(id)) invalid()
  const title = typeof item.title === 'string' ? item.title : '查询 ' + (index + 1)
  const draft: QueryDraft = {
    ...ctx, kind, id, title, schemaVersion: version,
    ...(typeof item.revision === 'string' ? { revision: item.revision } : {}),
    active: typeof item.active === 'boolean' ? item.active : index === 0,
    position: Number.isSafeInteger(item.position) ? Number(item.position) : index,
    createdAt: typeof item.createdAt === 'string' ? item.createdAt : now,
    updatedAt: typeof item.updatedAt === 'string' ? item.updatedAt : now
  }
  if (kind === 'dsl') {
    const text = item.dsl ?? (legacy ? item.queryText ?? item.content : undefined)
    if (typeof text !== 'string') invalid()
    draft.dsl = text
    draft.targetName = typeof item.targetName === 'string' ? item.targetName : ctx.resourceName
  } else {
    draft.form = readEditorForm(item.form ?? (legacy ? item : undefined), solr)
    if (!draft.form) invalid()
  }
  if (jsonBytes(draft) > QUERY_MAX_ENTRY_BYTES || sensitiveDraft(draft)) return null
  return draft
}

export function sensitiveDraft(draft: QueryDraft): boolean {
  return containsCredential(draft.connectionId) || containsCredential(draft.resourceName) ||
    containsCredential(draft.id) || containsCredential(draft.title) || containsCredential(draft.dsl ?? '') ||
    containsCredential(draft.targetName ?? '') || isSensitive(draft.form)
}

function readHistory(item: unknown, index: number, legacy: boolean, now: string): QueryHistoryEntry {
  if (!record(item)) invalid()
  validateRowVersion(item, legacy)
  if (item.queryOmitted !== undefined && typeof item.queryOmitted !== 'boolean') invalid()
  const ctx = context(item, legacy)
  const solr = ctx.queryLanguage === 'solr'
  const source = item.source ?? (legacy ? (solr ? 'simple' : 'dsl') : undefined)
  const id = item.id ?? (legacy ? 'legacy-history-' + index : undefined)
  if (!identifier(id) || (source !== 'simple' && source !== 'dsl') || (solr && source !== 'simple')) invalid()
  const status = item.status === 'running' && !active.has(id) ? 'interrupted' : item.status
  if (status !== 'running' && status !== 'success' && status !== 'failed' &&
      status !== 'cancelled' && status !== 'interrupted') invalid()
  const rawQuery = legacy && item.query === undefined
    ? (item.request === undefined && item.queryOmitted ? {} : item.request)
    : item.query
  if (!record(rawQuery)) invalid()
  const entry: QueryHistoryEntry = {
    ...ctx, id, source, status, schemaVersion: version, query: {},
    startedAt: typeof item.startedAt === 'string' ? item.startedAt : now
  }
  if (typeof item.finishedAt === 'string') entry.finishedAt = item.finishedAt
  else if (status === 'interrupted') entry.finishedAt = now
  for (const key of ['clientDurationMs', 'serverTook', 'total'] as const) {
    if (Number.isSafeInteger(item[key]) && Number(item[key]) >= 0) entry[key] = Number(item[key])
  }
  if (item.totalRelation === 'eq' || item.totalRelation === 'gte') entry.totalRelation = item.totalRelation
  if (typeof item.errorCode === 'string' && /^[a-z_]{1,64}$/.test(item.errorCode)) entry.errorCode = item.errorCode
  const form = item.form === undefined ? undefined : readEditorForm(item.form, solr)
  const replay = {
    title: typeof item.title === 'string' ? item.title : undefined,
    dsl: typeof item.dsl === 'string' ? item.dsl : undefined,
    query: rawQuery, form
  }
  if (item.queryOmitted || (item.form !== undefined && !form) || isSensitive(replay) ||
      jsonBytes(replay) > QUERY_MAX_ENTRY_BYTES) entry.queryOmitted = true
  else Object.assign(entry, replay)
  return entry
}

/** Newest first. Bound both the serialized byte size and number of rows. */
function bounded<T>(rows: T[], size: number, bytes: number): T[] {
  let used = 2
  let count = 0
  for (const row of rows) {
    used += jsonBytes(row) + (count ? 1 : 0)
    if (used > bytes || count === size) break
    count++
  }
  return rows.slice(0, count)
}

function boundWorkbench(data: QueryWorkbenchStoreData): void {
  data.drafts = bounded(data.drafts, QUERY_DRAFT_MAX_ENTRIES, QUERY_DRAFT_MAX_BYTES)
  data.history = bounded(data.history, QUERY_HISTORY_MAX_ENTRIES, QUERY_HISTORY_MAX_BYTES)
}

function pruneRuns(data: QueryWorkbenchStoreData): void {
  const running = new Set(data.history.filter(row => row.status === 'running').map(row => row.id))
  for (const id of active) if (!running.has(id)) active.delete(id)
}

/** Explicit changes always commit synchronously, including pending history.
 * A failed write leaves the last valid snapshot and timer in place. */
export function commitWorkbench(data: QueryWorkbenchStoreData): void {
  checkStamp()
  boundWorkbench(data)
  persistence().store = { ...data }
  discardBuffer()
  pruneRuns(data)
}

/** Coalesce rapid history transitions. The configured store's atomic write
 * and fsync must not block both dispatch and completion of each search. */
function bufferHistory(data: QueryWorkbenchStoreData): void {
  checkStamp()
  boundWorkbench(data)
  const now = performance.now()
  buffered = { data, stamp: buffered?.stamp ?? fileStamp(), since: buffered?.since ?? now }
  pruneRuns(data)
  clearTimeout(timer)
  timer = setTimeout(() => {
    try { flushQueryHistory() } catch { /* Retry on list, explicit commit or shutdown. */ }
  }, Math.min(100, Math.max(0, 500 - (now - buffered.since))))
}

export function flushQueryHistory(): void {
  if (buffered) commitWorkbench(buffered.data)
}

export function readPreferences(value: unknown): QueryPreferences {
  if (!record(value) || !identifier(value.connectionId) || typeof value.persistDrafts !== 'boolean' ||
      (value.history !== 'summary' && value.history !== 'full' && value.history !== 'off')) invalid()
  return { connectionId: value.connectionId, persistDrafts: value.persistDrafts, history: value.history }
}

export function getPreferences(data: QueryWorkbenchStoreData, connectionId: string): QueryPreferences {
  return data.preferences.find(pref => pref.connectionId === connectionId) ??
    { connectionId, persistDrafts: false, history: 'summary' }
}

export function loadQueryWorkbenchData(): QueryWorkbenchStoreData {
  checkStamp()
  const raw = buffered ? { ...buffered.data } : persistence().store
  const now = new Date().toISOString()
  if (!Object.keys(raw).length) return { schemaVersion: version, preferences: [], drafts: [], history: [] }
  const legacy = raw.schemaVersion === 0 || raw.schemaVersion === 1 ||
    (raw.schemaVersion === undefined && ('drafts' in raw || 'history' in raw))
  if (!legacy && raw.schemaVersion !== version) invalid()
  if (legacy && !('drafts' in raw || 'history' in raw)) invalid()
  const drafts = legacy && raw.drafts === undefined ? [] : raw.drafts
  const history = legacy && raw.history === undefined ? [] : raw.history
  const preferences = legacy && raw.preferences === undefined ? [] : raw.preferences
  if (!Array.isArray(drafts) || !Array.isArray(history) || !Array.isArray(preferences)) invalid()
  const data: QueryWorkbenchStoreData = {
    schemaVersion: version, preferences: preferences.map(readPreferences),
    drafts: drafts.map((item, i) => readDraft(item, i, legacy, now)).filter((d): d is QueryDraft => d !== null),
    history: history.map((item, i) => readHistory(item, i, legacy, now))
  }
  if (new Set(data.preferences.map(row => row.connectionId)).size !== data.preferences.length ||
      new Set(data.drafts.map(row => row.id)).size !== data.drafts.length ||
      new Set(data.history.map(row => row.id)).size !== data.history.length) invalid()
  // Never replace a malformed or newer file with defaults. Only write after
  // every row has passed validation. Old running rows become interrupted once.
  const changed = data.history.some((entry, i) =>
    entry.status !== history[i].status || (entry.queryOmitted && !history[i].queryOmitted))
  data.history = data.history.filter(entry => !containsCredential(entry.resourceName) &&
    !containsCredential(entry.connectionId) && !containsCredential(entry.id))
  data.preferences = data.preferences.filter(row => !containsCredential(row.connectionId))
  if (legacy || changed || drafts.length !== data.drafts.length ||
      history.length !== data.history.length || preferences.length !== data.preferences.length) {
    commitWorkbench(data)
  }
  return data
}

export function matchesDraft(draft: QueryDraft, context: QueryDraftContext): boolean {
  return draft.connectionId === context.connectionId && draft.resourceName === context.resourceName &&
    draft.kind === context.kind && draft.queryLanguage === context.queryLanguage
}

export function matchesHistory(entry: QueryHistoryEntry, filter: QueryHistoryListRequest): boolean {
  return entry.connectionId === filter.connectionId && entry.resourceName === filter.resourceName &&
    entry.source === filter.source && entry.queryLanguage === filter.queryLanguage
}

export function startHistory(data: QueryWorkbenchStoreData, entry: QueryHistoryEntry): void {
  data.history.unshift(entry)
  bufferHistory(data)
  active.add(entry.id)
}

export function finishHistory(id: string, update: Partial<QueryHistoryEntry>): void {
  if (!active.has(id)) return
  try {
    const data = loadQueryWorkbenchData()
    const entry = data.history.find(row => row.id === id)
    if (!entry || entry.status !== 'running') return
    Object.assign(entry, update, {
      finishedAt: new Date().toISOString(),
      clientDurationMs: Math.max(0, Date.now() - Date.parse(entry.startedAt))
    })
    bufferHistory(data)
  } finally {
    active.delete(id)
  }
}


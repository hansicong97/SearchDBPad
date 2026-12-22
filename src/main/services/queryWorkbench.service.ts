import { randomUUID } from 'node:crypto'
import type {
  ApiResponse, QueryDraft, QueryDraftContext, QueryDraftSaveResult, QueryHistoryCapture,
  QueryHistoryClearResult, QueryHistoryEntry, QueryHistoryListRequest, QueryPreferences,
  QueryWorkbenchSnapshot, QueryCleanupSnapshot
} from '../../shared/ipc'
import { QUERY_DRAFT_MAX_BYTES, QUERY_DRAFT_MAX_ENTRIES, QUERY_HISTORY_MAX_ENTRIES,
  QUERY_MAX_ENTRY_BYTES, QUERY_WORKBENCH_SCHEMA_VERSION } from '../../shared/ipc'
import type { SearchQueryResult } from '../../shared/searchEngine'
import { assertNonEmptyString, assertObject, assertResourceName } from './requestValidation'
import { containsCredential, isSensitive, jsonBytes, readEditorForm } from '../store/queryContent'
import {
  commitWorkbench, finishHistory, flushQueryHistory, getPreferences, loadQueryWorkbenchData, matchesDraft,
  matchesHistory, sensitiveDraft, startHistory
} from '../store/queryWorkbenchStore'

class InvalidInput extends Error {}
function invalid(message = '请检查工作台参数'): never { throw new InvalidInput(message) }

function response<T>(operation: string, action: () => T): ApiResponse<T> {
  try { return { success: true, data: action() } }
  catch (error) {
    if (error instanceof InvalidInput) {
      return { success: false, error: { code: 'invalid_request', operation, message: error.message } }
    }
    return { success: false, error: { code: 'operation_failed', operation,
      message: '无法读写本机工作台数据，请检查文件格式、版本和磁盘权限。可继续在本次会话中编辑。' } }
  }
}

function object(value: unknown): asserts value is Record<string, unknown> {
  try { assertObject(value) } catch { invalid() }
}
function identifier(value: unknown, max = 256): string {
  try { assertNonEmptyString(value) } catch { invalid() }
  if (value.length > max) invalid()
  return value
}
function context(value: Record<string, unknown>) {
  const connectionId = identifier(value.connectionId)
  const resourceName = identifier(value.resourceName, 512)
  try { assertResourceName(resourceName) } catch { invalid() }
  const queryLanguage = value.queryLanguage
  if (queryLanguage !== 'elasticsearch-dsl' && queryLanguage !== 'solr') invalid()
  return { connectionId, resourceName, queryLanguage } as const
}

function draftContext(value: Record<string, unknown>): QueryDraftContext {
  const ctx = context(value)
  const kind = value.kind
  if ((kind !== 'simple' && kind !== 'dsl' && kind !== 'solr') || (ctx.queryLanguage === 'solr') !== (kind === 'solr')) invalid()
  return { ...ctx, kind }
}

function historyContext(value: Record<string, unknown>): QueryHistoryListRequest {
  const ctx = context(value)
  const source = value.source
  if ((source !== 'dsl' && source !== 'simple') || (source === 'dsl' && ctx.queryLanguage === 'solr')) invalid()
  return { ...ctx, source }
}

export function loadQueryWorkbench(request: unknown): ApiResponse<QueryWorkbenchSnapshot> {
  return response('query-workbench:load', () => {
    object(request)
    const ctx = draftContext(request)
    const data = loadQueryWorkbenchData()
    const preferences = getPreferences(data, ctx.connectionId)
    const drafts = preferences.persistDrafts
      ? data.drafts.filter(row => matchesDraft(row, ctx)).sort((a, b) => a.position - b.position)
      : []
    return { preferences, drafts }
  })
}

export function previewQueryCleanup(request: unknown): ApiResponse<QueryCleanupSnapshot> {
  return response('query-workbench:preview-cleanup', () => {
    object(request)
    const connectionId = identifier(request.connectionId)
    const data = loadQueryWorkbenchData()
    return {
      connectionId,
      drafts: data.drafts.filter(row => row.connectionId === connectionId).map(({ id, revision }) => ({ id, revision: revision ?? 'legacy' })),
      historyIds: data.history.filter(row => row.connectionId === connectionId).map(row => row.id)
    }
  })
}

export function configureQueryWorkbench(request: unknown): ApiResponse<QueryPreferences> {
  return response('query-workbench:configure', () => {
    object(request)
    const connectionId = identifier(request.connectionId)
    const { persistDrafts, history, removeDrafts, removeHistory, cleanup } = request
    if (containsCredential(connectionId)) invalid()
    if (typeof persistDrafts !== 'boolean' || (history !== 'summary' && history !== 'full' && history !== 'off') ||
        (removeDrafts !== undefined && typeof removeDrafts !== 'boolean') ||
        (removeHistory !== undefined && typeof removeHistory !== 'boolean') ||
        (removeDrafts && persistDrafts)) invalid()
    const prefs: QueryPreferences = { connectionId, history, persistDrafts }
    const data = loadQueryWorkbenchData()
    data.preferences = [...data.preferences.filter(row => row.connectionId !== connectionId), prefs]
    if (removeDrafts || removeHistory) {
      object(cleanup)
      if (cleanup.connectionId !== connectionId || !Array.isArray(cleanup.drafts) ||
          cleanup.drafts.length > QUERY_DRAFT_MAX_ENTRIES || !Array.isArray(cleanup.historyIds) ||
          cleanup.historyIds.length > QUERY_HISTORY_MAX_ENTRIES) invalid()
      const drafts = new Map(cleanup.drafts.map(item => {
        object(item)
        return [identifier(item.id, 200), identifier(item.revision)] as const
      }))
      const historyIds = new Set(cleanup.historyIds.map(id => identifier(id, 200)))
      if (removeDrafts) data.drafts = data.drafts.filter(row =>
        row.connectionId !== connectionId || drafts.get(row.id) !== (row.revision ?? 'legacy'))
      if (removeHistory) data.history = data.history.filter(row =>
        row.connectionId !== connectionId || !historyIds.has(row.id))
    }
    commitWorkbench(data)
    return prefs
  })
}

export function saveQueryWorkbench(request: unknown): ApiResponse<QueryDraftSaveResult> {
  return response('query-workbench:save', () => {
    object(request)
    const ctx = draftContext(request)
    if (!Array.isArray(request.editors) || request.editors.length > QUERY_DRAFT_MAX_ENTRIES ||
        (ctx.kind !== 'dsl' && request.editors.length > 1)) invalid('草稿数量超过上限')
    const data = loadQueryWorkbenchData()
    if (!getPreferences(data, ctx.connectionId).persistDrafts) invalid('当前连接未开启本地草稿')
    const existing = new Map(data.drafts.filter(row => matchesDraft(row, ctx)).map(row => [row.id, row]))
    const remaining = data.drafts.filter(row => !matchesDraft(row, ctx))
    const seen = new Set(remaining.map(row => row.id))
    const drafts: QueryDraft[] = []
    const now = new Date().toISOString()
    let activeCount = 0
    for (const [position, item] of request.editors.entries()) {
      object(item)
      const id = identifier(item.id, 200)
      if (seen.has(id) || typeof item.active !== 'boolean') invalid()
      seen.add(id)
      if (item.active) activeCount++
      const draft: QueryDraft = {
        schemaVersion: QUERY_WORKBENCH_SCHEMA_VERSION, revision: randomUUID(),
        ...ctx, id, title: identifier(item.title, 128), position, active: item.active,
        createdAt: existing.get(id)?.createdAt ?? now, updatedAt: now
      }
      if (ctx.kind === 'dsl') {
        const targetName = item.targetName ?? ctx.resourceName
        if (typeof targetName !== 'string' || targetName.length > 512 || /[\x00-\x1f\x7f]/.test(targetName)) invalid()
        // A draft can contain LF, CRLF, tabs and unfinished JSON. Parsing it
        // here would silently change whitespace and 64-bit numeric literals.
        if (typeof item.dsl !== 'string' || /[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]/.test(item.dsl)) invalid()
        draft.targetName = targetName
        draft.dsl = item.dsl
      } else {
        draft.form = readEditorForm(item.form, ctx.kind === 'solr')
        if (!draft.form) invalid()
      }
      if (jsonBytes(draft) > QUERY_MAX_ENTRY_BYTES) invalid('单条草稿超过 256 KiB，未覆盖原草稿')
      if (!sensitiveDraft(draft)) drafts.push(draft)
    }
    if (request.editors.length && activeCount !== 1) invalid('请保留一个活动标签')
    if (drafts.length && !drafts.some(row => row.active)) drafts[0].active = true
    if (jsonBytes(drafts) > QUERY_DRAFT_MAX_BYTES) invalid('当前草稿总量超过 2 MiB，未覆盖原草稿')
    data.drafts = [...drafts, ...remaining]
    const total = data.drafts.length
    commitWorkbench(data)
    return { saved: drafts.length, omitted: request.editors.length - drafts.length, evicted: total - data.drafts.length }
  })
}

export function listQueryHistory(request?: unknown): ApiResponse<QueryHistoryEntry[]> {
  return response('query-history:list', () => {
    object(request)
    const filter = historyContext(request)
    flushQueryHistory()
    return loadQueryWorkbenchData().history.filter(row => matchesHistory(row, filter))
  })
}

function removeHistory(filter: QueryHistoryListRequest, ids: Set<string>): number {
  const data = loadQueryWorkbenchData()
  const previous = data.history.length
  data.history = data.history.filter(row => !ids.has(row.id) || !matchesHistory(row, filter))
  if (previous !== data.history.length) commitWorkbench(data)
  return previous - data.history.length
}

export function deleteQueryHistory(request: unknown): ApiResponse<{ id: string }> {
  return response('query-history:delete', () => {
    object(request)
    const id = identifier(request.id, 200)
    if (!removeHistory(historyContext(request), new Set([id]))) invalid('历史记录已不存在')
    return { id }
  })
}

export function clearQueryHistory(request?: unknown): ApiResponse<QueryHistoryClearResult> {
  return response('query-history:clear', () => {
    object(request)
    const ctx = historyContext(request)
    if (!Array.isArray(request.ids) || !request.ids.length || request.ids.length > QUERY_HISTORY_MAX_ENTRIES) invalid()
    return { removed: removeHistory(ctx, new Set(request.ids.map(id => identifier(id, 200)))) }
  })
}

type QueryHistoryStartInput = QueryHistoryListRequest & Pick<QueryHistoryCapture, 'form' | 'dsl' | 'title'> & {
  query: Record<string, unknown>
}

/** History writes are best effort. A storage error must not replace a search
 * response, and a renderer cannot override the main-process privacy policy. */
export function beginQueryHistory(input: QueryHistoryStartInput): string | null {
  try {
    const ctx = historyContext({ ...input })
    // The editable target is present even in a summary. If it contains a
    // credential there is no safe identifier to keep for later retrieval.
    if (containsCredential(ctx.resourceName) || containsCredential(ctx.connectionId)) return null
    object(input.query)
    const data = loadQueryWorkbenchData()
    const { history } = getPreferences(data, ctx.connectionId)
    if (history === 'off') return null
    const entry: QueryHistoryEntry = {
      schemaVersion: QUERY_WORKBENCH_SCHEMA_VERSION, id: randomUUID(), ...ctx,
      startedAt: new Date().toISOString(), status: 'running', query: {}
    }
    if (history === 'full') {
      const form = input.form === undefined ? undefined : readEditorForm(input.form, ctx.queryLanguage === 'solr')
      const replay = {
        query: input.query, form,
        dsl: ctx.source === 'dsl' && typeof input.dsl === 'string' ? input.dsl : undefined,
        title: typeof input.title === 'string' && input.title.length <= 128 ? input.title : undefined
      }
      if ((input.form !== undefined && !form) || jsonBytes(replay) > QUERY_MAX_ENTRY_BYTES || isSensitive(replay)) {
        entry.queryOmitted = true
      } else Object.assign(entry, replay)
    } else entry.queryOmitted = true
    startHistory(data, entry)
    return entry.id
  } catch { return null }
}

export function finishQueryHistory(id: string | null, result: ApiResponse<SearchQueryResult>): void {
  if (!id) return
  try {
    if (result.success && result.data) {
      const { total, totalRelation, took } = result.data
      finishHistory(id, { status: 'success', total, totalRelation, serverTook: took })
    } else {
      const code = result.error?.code ?? 'operation_failed'
      finishHistory(id, { status: code === 'cancelled' ? 'cancelled' : 'failed',
        errorCode: /^[a-z_]{1,64}$/.test(code) ? code : 'operation_failed' })
    }
  } catch { /* History is optional. */ }
}

export function cancelQueryHistory(id: string | null): void {
  finishQueryHistory(id, { success: false, error: { code: 'cancelled', message: '请求已取消' } })
}


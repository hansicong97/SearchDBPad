import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushQueryHistory } from '../../src/main/store/queryWorkbenchStore'
import type { QueryDraftBatch, QueryHistoryListRequest, QueryPreferences } from '../../src/shared/ipc'
import { QUERY_WORKBENCH_SCHEMA_VERSION } from '../../src/shared/ipc'

const storage = vi.hoisted(() => ({ raw: {} as Record<string, unknown>, fail: false, writes: 0 }))
vi.mock('electron-store', () => ({
  default: class {
    get store() {
      if (storage.fail) throw new Error('private path')
      return structuredClone(storage.raw)
    }
    set store(value) {
      if (storage.fail) throw new Error('private path')
      storage.raw = structuredClone(value)
      storage.writes++
    }
  }
}))

import {
  beginQueryHistory, cancelQueryHistory, clearQueryHistory, configureQueryWorkbench,
  finishQueryHistory, listQueryHistory, loadQueryWorkbench, previewQueryCleanup, saveQueryWorkbench
} from '../../src/main/services/queryWorkbench.service'

const context = { connectionId: 'dev', resourceName: 'books', queryLanguage: 'elasticsearch-dsl', kind: 'dsl' } as const
const filter: QueryHistoryListRequest = { ...context, source: 'dsl' }
const prefs: QueryPreferences = { connectionId: 'dev', history: 'full', persistDrafts: true }
const dsl = '{\r\n\t"term": {"id":9007199254740993}\r\n}'
const snapshot: QueryDraftBatch = {
  ...context,
  editors: [
    { id: 'one', title: 'First', dsl, targetName: 'catalog', active: false },
    { id: 'two', title: 'Second', dsl: '{\n  "query": ', active: true }
  ]
}
const search = { ...filter, query: { query: { match_all: {} } } }
const result = { success: true, data: { total: 0, hits: [], resourceName: 'books', connectionId: 'dev', took: 3, totalRelation: 'eq' as const } }

beforeEach(() => {
  storage.raw = { schemaVersion: QUERY_WORKBENCH_SCHEMA_VERSION, drafts: [], history: [], preferences: [] }
  storage.fail = false
  storage.writes = 0
})

afterEach(() => {
  storage.fail = false
  flushQueryHistory()
  vi.useRealTimers()
})

describe('query workbench typed boundary', () => {
  it('coalesces start and finish, persists a running checkpoint and flushes terminal state at shutdown', () => {
    vi.useFakeTimers()
    const first = beginQueryHistory(search)
    finishQueryHistory(first, result)
    expect(storage.writes).toBe(0)
    vi.advanceTimersByTime(120)
    expect(storage.writes).toBe(1)
    expect(storage.raw.history).toMatchObject([{ status: 'success' }])
    const slow = beginQueryHistory(search)
    vi.advanceTimersByTime(120)
    expect(storage.raw.history).toMatchObject([{ status: 'running' }, { status: 'success' }])
    cancelQueryHistory(slow)
    flushQueryHistory()
    vi.advanceTimersByTime(500)
    expect(storage.writes).toBe(3)
    expect(storage.raw.history).toMatchObject([{ status: 'cancelled' }, { status: 'success' }])
  })

  it('retains a failed history write for retry and never resurrects a row cleared before flush', () => {
    vi.useFakeTimers()
    const id = beginQueryHistory(search)
    finishQueryHistory(id, result)
    storage.fail = true
    vi.advanceTimersByTime(120)
    expect(listQueryHistory(filter).success).toBe(false)
    storage.fail = false
    expect(listQueryHistory(filter).data?.[0]).toMatchObject({ status: 'success' })
    const other = beginQueryHistory(search)
    expect(clearQueryHistory({ ...filter, ids: [other] }).data?.removed).toBe(1)
    finishQueryHistory(other, result)
    vi.advanceTimersByTime(500)
    expect(storage.raw.history).toMatchObject([{ id }])
  })

  it('defaults to a memory-only editor and summaries, with no user-provided title or replay body', () => {
    expect(loadQueryWorkbench(context).data?.preferences).toEqual({ connectionId: 'dev', history: 'summary', persistDrafts: false })
    expect(saveQueryWorkbench(snapshot).success).toBe(false)
    beginQueryHistory({ ...search, title: 'private title', query: { term: { name: 'private value' } } })
    expect(listQueryHistory(filter).data?.[0]).toMatchObject({ queryOmitted: true, query: {} })
    expect(JSON.stringify(storage.raw)).not.toMatch(/private|9007199254740993/)
    expect(loadQueryWorkbench({ ...context, connectionId: 'other' }).data?.drafts).toEqual([])
  })

  it('preserves editor text, positions and a distinct target, replacing closed tabs atomically', () => {
    configureQueryWorkbench(prefs)
    expect(saveQueryWorkbench(snapshot).data?.saved).toBe(2)
    expect(loadQueryWorkbench(context).data?.drafts).toMatchObject(snapshot.editors)
    const next = { ...snapshot, editors: [{ ...snapshot.editors[0], active: true }] }
    expect(saveQueryWorkbench(next).data?.saved).toBe(1)
    expect(loadQueryWorkbench(context).data?.drafts).toMatchObject([{ ...next.editors[0], position: 0 }])
    expect(saveQueryWorkbench({ ...snapshot, editors: [null] }).success).toBe(false)
    expect(saveQueryWorkbench({ ...snapshot, editors: [next.editors[0], next.editors[0]] }).success).toBe(false)
    expect(loadQueryWorkbench(context).data?.drafts).toHaveLength(1)
  })

  it('omits known sensitive DSL, form fields and free text including incomplete and escaped keys', () => {
    configureQueryWorkbench(prefs)
    for (const text of ['{"token":"test-canary"', '{"access\\u005ftoken":"test-canary"}', '{"password":"a\\"test-canary"}']) {
      expect(saveQueryWorkbench({ ...context, editors: [{ id: 'one', dsl: text, active: true, title: 'draft' }] }).data?.omitted).toBe(1)
      beginQueryHistory({ ...search, dsl: text })
    }
    for (const [kind, queryLanguage, form] of [
      ['simple', 'elasticsearch-dsl', { field: 'password', operator: 'match', value: 'test-canary' }],
      ['solr', 'solr', { q: '*:*', fq: ['token:test-canary'], start: '0', rows: '20', sort: '' }]
    ] as const) {
      const input = { ...context, kind, queryLanguage, editors: [{ id: 'one', title: 'draft', active: true, form }] }
      expect(saveQueryWorkbench(input).data?.omitted).toBe(1)
    }
    expect(listQueryHistory(filter).data?.every(entry => entry.queryOmitted)).toBe(true)
    expect(JSON.stringify(storage.raw)).not.toContain('test-canary')
  })

  it('skips sensitive execution targets in summaries and full history, including draft owner fields', () => {
    for (const resourceName of ['password=canary', 'authorization:canary', 'api_key=canary']) {
      for (const history of ['summary', 'full']) {
        configureQueryWorkbench({ ...prefs, history })
        expect(beginQueryHistory({ ...search, resourceName })).toBeNull()
        expect(saveQueryWorkbench({ ...snapshot, resourceName }).data?.omitted).toBe(2)
      }
    }
    flushQueryHistory()
    expect(JSON.stringify(storage.raw)).not.toContain('canary')
  })

  it('requires a cleanup snapshot and protects additions and changes made during confirmation', () => {
    vi.useFakeTimers()
    configureQueryWorkbench(prefs)
    saveQueryWorkbench(snapshot)
    const old = beginQueryHistory(search)
    const cleanup = previewQueryCleanup(context).data!
    expect(cleanup.drafts).toHaveLength(2)
    expect(cleanup.historyIds).toEqual([old])
    expect(JSON.stringify(cleanup)).not.toContain('query')
    // Saving in the same millisecond must still produce a different revision.
    const recent = beginQueryHistory(search)
    const changed = { ...snapshot.editors[1], dsl: 'new draft' }
    saveQueryWorkbench({ ...snapshot, editors: [changed] })
    expect(previewQueryCleanup(context).data?.drafts[0].revision).not.toBe(cleanup.drafts[1].revision)
    const request = { ...prefs, persistDrafts: false, removeHistory: true, removeDrafts: true }
    expect(configureQueryWorkbench(request).success).toBe(false)
    expect(configureQueryWorkbench({ ...request, cleanup: { ...cleanup, connectionId: 'other' } }).success).toBe(false)
    expect(configureQueryWorkbench({ ...request, cleanup }).success).toBe(true)
    finishQueryHistory(old, result)
    finishQueryHistory(recent, result)
    configureQueryWorkbench(prefs)
    expect(loadQueryWorkbench(context).data?.drafts).toMatchObject([changed])
    expect(listQueryHistory(filter).data).toMatchObject([{ id: recent, status: 'success' }])
  })

  it('stores safe form snapshots only when opted in and clears only explicitly selected records', () => {
    configureQueryWorkbench(prefs)
    const form = { field: 'sku', operator: 'term', value: '000777' }
    const req = { ...filter, source: 'simple' as const }
    const id = beginQueryHistory({ ...req, query: { term: { sku: '000777' } }, form })
    expect(listQueryHistory(req).data?.[0].form).toEqual(form)
    beginQueryHistory({ ...search, source: 'simple' })
    beginQueryHistory(search)
    expect(clearQueryHistory({ ...filter, ids: [id] }).data?.removed).toBe(0)
    expect(clearQueryHistory({ ...req, ids: [id] }).data?.removed).toBe(1)
    expect(listQueryHistory(req).data).toHaveLength(1)
    expect(listQueryHistory(filter).data).toHaveLength(1)
    expect(clearQueryHistory().success).toBe(false)
    expect(configureQueryWorkbench({ ...prefs, history: 'off', removeHistory: true, cleanup: previewQueryCleanup(context).data }).success).toBe(true)
    expect(beginQueryHistory(search)).toBeNull()
    expect(listQueryHistory(filter).data).toHaveLength(0)
  })

  it('makes a cancellation terminal even after late success and ignores deleted runs', () => {
    const id = beginQueryHistory(search)
    cancelQueryHistory(id)
    finishQueryHistory(id, result)
    expect(listQueryHistory(filter).data?.[0]).toMatchObject({ status: 'cancelled', errorCode: 'cancelled' })
    const runningId = beginQueryHistory(search)
    clearQueryHistory({ ...filter, ids: [runningId] })
    finishQueryHistory(runningId, result)
    expect(listQueryHistory(filter).data).toHaveLength(1)
  })

  it('respects retained drafts and clearing choices when opt-in changes, including late writes', () => {
    configureQueryWorkbench(prefs)
    saveQueryWorkbench(snapshot)
    const other = { ...prefs, connectionId: 'other' }
    configureQueryWorkbench(other)
    saveQueryWorkbench({ ...snapshot, connectionId: other.connectionId, editors: [
      { id: 'x', title: 'x', active: true, dsl: '{}' }
    ] })
    const old = beginQueryHistory(search)
    const disabled = { ...prefs, persistDrafts: false, history: 'off' }
    expect(configureQueryWorkbench(disabled).success).toBe(true)
    expect(saveQueryWorkbench({ ...snapshot, editors: [] }).success).toBe(false)
    expect(loadQueryWorkbench(context).data?.drafts).toEqual([])
    expect(beginQueryHistory(search)).toBeNull()
    expect(configureQueryWorkbench(prefs).success).toBe(true)
    expect(loadQueryWorkbench(context).data?.drafts).toMatchObject(snapshot.editors)
    expect(configureQueryWorkbench({ ...disabled, removeDrafts: true, removeHistory: true, cleanup: previewQueryCleanup(context).data }).success).toBe(true)
    finishQueryHistory(old, result)
    configureQueryWorkbench(prefs)
    expect(loadQueryWorkbench(context).data?.drafts).toEqual([])
    expect(listQueryHistory(filter).data).toEqual([])
    expect(loadQueryWorkbench({ ...context, connectionId: 'other' }).data?.drafts).toHaveLength(1)
  })

  it('preserves an ordered Solr snapshot and refuses unsupported or malformed editors', () => {
    configureQueryWorkbench(prefs)
    const solr = { ...context, queryLanguage: 'solr', kind: 'solr' }
    const form = { q: ' sku:abc ', fq: ['status:done', '', 'cost:[10 TO *]'], start: '00', rows: '0020', sort: 'id desc' }
    const item = { id: 'solr', active: true, title: 'Solr', form }
    expect(saveQueryWorkbench({ ...solr, editors: [item] }).success).toBe(true)
    expect(loadQueryWorkbench(solr).data?.drafts[0].form).toEqual(form)
    expect(saveQueryWorkbench({ ...solr, editors: [{ ...item, form: { ...form, fq: ['ok', 13] } }] }).success).toBe(false)
    expect(saveQueryWorkbench({ ...context, kind: 'simple', editors: [{
      ...item, form: { field: 'sku', operator: 'unsupported', value: 'x' }
    }] }).success).toBe(false)
    expect(loadQueryWorkbench(solr).data?.drafts[0].form).toEqual(form)
    expect(configureQueryWorkbench({ ...prefs, removeDrafts: true }).success).toBe(false)
    expect(configureQueryWorkbench({ ...prefs, removeHistory: 'yes' }).success).toBe(false)
    expect(configureQueryWorkbench({ ...prefs, history: 'all' }).success).toBe(false)
  })

  it('rejects oversize drafts atomically and keeps oversized history replay disabled', () => {
    configureQueryWorkbench(prefs)
    expect(saveQueryWorkbench(snapshot).success).toBe(true)
    const text = '测'.repeat(100_000)
    expect(saveQueryWorkbench({ ...context, editors: [{ id: 'big', title: 'big', active: true, dsl: text }] }).success).toBe(false)
    expect(loadQueryWorkbench(context).data?.drafts).toMatchObject(snapshot.editors)
    beginQueryHistory({ ...search, dsl: text })
    expect(listQueryHistory(filter).data?.[0]).toMatchObject({ queryOmitted: true, query: {} })
  })

  it('refuses a newer or corrupted file and does not echo internal failures', () => {
    for (const raw of [{ ...storage.raw, schemaVersion: 999 }, { ...storage.raw, drafts: 'invalid' }]) {
      storage.raw = structuredClone(raw)
      expect(loadQueryWorkbench(context).success).toBe(false)
      expect(configureQueryWorkbench(prefs).success).toBe(false)
      expect(beginQueryHistory(search)).toBeNull()
      expect(storage.raw).toEqual(raw)
    }
    storage.fail = true
    const failure = loadQueryWorkbench(context)
    expect(failure.success).toBe(false)
    expect(JSON.stringify(failure)).not.toContain('private path')
  })
})

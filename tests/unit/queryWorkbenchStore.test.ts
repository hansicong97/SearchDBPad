import { beforeEach, describe, expect, it, vi } from 'vitest'
import { QUERY_DRAFT_MAX_BYTES, QUERY_DRAFT_MAX_ENTRIES, QUERY_HISTORY_MAX_ENTRIES, QUERY_WORKBENCH_SCHEMA_VERSION } from '../../src/shared/ipc'
import { commitWorkbench, loadQueryWorkbenchData, matchesHistory } from '../../src/main/store/queryWorkbenchStore'
import { containsCredential, jsonBytes } from '../../src/main/store/queryContent'

const storage = vi.hoisted(() => ({ raw: {} as Record<string, unknown>, writes: 0 }))
vi.mock('electron-store', () => ({
  default: class {
    get store() { return structuredClone(storage.raw) }
    set store(value) { storage.raw = structuredClone(value); storage.writes++ }
  }
}))

const ctx = { connectionId: 'dev', resourceName: 'books', queryLanguage: 'elasticsearch-dsl' } as const
const draft = {
  ...ctx, id: 'd', schemaVersion: QUERY_WORKBENCH_SCHEMA_VERSION, kind: 'dsl', title: '查询',
  dsl: '{"query":{}}', position: 0, active: true, createdAt: '2026-01-01', updatedAt: '2026-01-01'
} as const
const history = {
  ...ctx, id: 'h', schemaVersion: QUERY_WORKBENCH_SCHEMA_VERSION, source: 'dsl',
  query: { query: {} }, status: 'success', startedAt: '2026-01-01'
} as const

beforeEach(() => { storage.raw = {}; storage.writes = 0 })

describe('query workbench persistence', () => {
  it('migrates legacy rows, never replays credential data, and interrupts stale runs once', () => {
    storage.raw = {
      schemaVersion: 0,
      drafts: [
        { connectionId: 'dev', indexName: 'books', dsl: '{\n  "query": ' },
        { ...draft, id: 'unsafe', dsl: '{"password":"test-canary"}' }
      ],
      history: [{ ...history, status: 'running', query: { token: 'test-canary' } }]
    }
    const data = loadQueryWorkbenchData()
    expect(data.schemaVersion).toBe(QUERY_WORKBENCH_SCHEMA_VERSION)
    expect(data.drafts).toMatchObject([{ ...ctx, targetName: 'books', dsl: '{\n  "query": ' }])
    expect(data.history).toMatchObject([{ status: 'interrupted', queryOmitted: true, query: {} }])
    expect(JSON.stringify(storage.raw)).not.toContain('test-canary')
    expect(loadQueryWorkbenchData().history[0].finishedAt).toEqual(data.history[0].finishedAt)
    expect(storage.writes).toBe(1)
  })

  it('keeps the newest rows at independent count limits and commits both lists once', () => {
    const data = loadQueryWorkbenchData()
    data.drafts = Array.from({ length: QUERY_DRAFT_MAX_ENTRIES + 1 }, (_, i) => ({ ...draft, id: 'd' + i }))
    data.history = Array.from({ length: QUERY_HISTORY_MAX_ENTRIES + 2 }, (_, i) => ({ ...history, id: 'h' + i }))
    commitWorkbench(data)
    const loaded = loadQueryWorkbenchData()
    expect(loaded.drafts).toHaveLength(QUERY_DRAFT_MAX_ENTRIES)
    expect(loaded.history).toHaveLength(QUERY_HISTORY_MAX_ENTRIES)
    expect(loaded.history[0].id).toBe('h0')
    expect(loaded.drafts[0].id).toBe('d0')
    expect(storage.writes).toBe(1)
  })

  it('bounds bytes in UTF-8 and leaves the other list independent', () => {
    const data = loadQueryWorkbenchData()
    data.drafts = Array.from({ length: 20 }, (_, i) => ({ ...draft, id: 'd' + i, dsl: '书'.repeat(70000) }))
    data.history = [history]
    commitWorkbench(data)
    expect(jsonBytes(data.drafts)).toBeLessThanOrEqual(QUERY_DRAFT_MAX_BYTES)
    expect(data.drafts.length).toBeLessThan(20)
    expect(loadQueryWorkbenchData().history).toHaveLength(1)
  })

  it('preserves malformed content instead of overwriting the independent profile', () => {
    storage.raw = { schemaVersion: 1, drafts: 'not-an-array', history: [null] }
    expect(() => loadQueryWorkbenchData()).toThrow()
    expect(storage.writes).toBe(0)
    expect(storage.raw.drafts).toBe('not-an-array')
  })

  it('preserves malformed legacy containers and newer row versions without partial migration', () => {
    for (const parts of [
      { history: null }, { drafts: null }, { preferences: null },
      { history: [{ ...history, schemaVersion: 999 }] },
      { drafts: [{ ...draft, schemaVersion: '2' }] },
      { drafts: [{ ...draft, schemaVersion: 999, dsl: '{"password":"example"}' }] },
      { drafts: [{ ...draft, position: -1 }] },
      { drafts: [{ ...draft, title: null }] },
      { drafts: [{ ...draft, active: 'false' }] },
      { history: [{ ...history, query: null }] }
    ]) {
      storage.raw = { schemaVersion: 1, history: [], drafts: [], ...parts }
      const original = structuredClone(storage.raw)
      expect(() => loadQueryWorkbenchData()).toThrow()
      expect(storage.raw).toEqual(original)
      expect(storage.writes).toBe(0)
    }
  })

  it('removes sensitive resource names when reading otherwise valid drafts and history', () => {
    const resourceName = 'password=canary'
    storage.raw = { schemaVersion: QUERY_WORKBENCH_SCHEMA_VERSION, preferences: [],
      drafts: [{ ...draft, resourceName, targetName: 'public' }], history: [{ ...history, resourceName }, { ...history, id: 'ok' }] }
    const data = loadQueryWorkbenchData()
    expect(data.drafts).toEqual([])
    expect(data.history).toMatchObject([{ id: 'ok' }])
    expect(JSON.stringify(storage.raw)).not.toContain('canary')
  })

  it('leaves duplicate IDs and newer per-entry formats intact on disk', () => {
    for (const parts of [
      { history: [history, history] },
      { history: [{ ...history, schemaVersion: 99 }] },
      { drafts: [draft, draft] },
      { drafts: [{ ...draft, schemaVersion: 99 }] },
      { drafts: [{ ...draft, targetName: false }] }
    ]) {
      storage.raw = { schemaVersion: QUERY_WORKBENCH_SCHEMA_VERSION, preferences: [], history: [], drafts: [], ...parts }
      expect(() => loadQueryWorkbenchData()).toThrow()
      expect(storage.writes).toBe(0)
    }
  })

  it('detects credential hints in nested or unfinished text without matching compass and tokenizers', () => {
    expect(containsCredential('{"query":{"term":{"password":"not finished')).toBe(true)
    expect(containsCredential('https://dummy:example@host.test')).toBe(true)
    expect(containsCredential('{"term":{"compass":"tokenizers"}}')).toBe(false)
    expect(containsCredential('{"term":{"api_key":"x"}}')).toBe(true)
  })

  it('matches connection, resource, source and language together', () => {
    const filter = { ...ctx, source: 'dsl' as const }
    expect(matchesHistory(history, filter)).toBe(true)
    expect(matchesHistory(history, { ...filter, source: 'simple' })).toBe(false)
    expect(matchesHistory(history, { ...filter, resourceName: 'other' })).toBe(false)
    expect(matchesHistory(history, { ...filter, connectionId: 'prod' })).toBe(false)
    expect(matchesHistory(history, { ...filter, queryLanguage: 'solr' })).toBe(false)
  })
})


import { afterEach, describe, expect, it, vi } from 'vitest'
import type { ApiResponse, QueryDraftBatch, QueryDraftSaveResult } from '../../src/shared/ipc'
import { QUERY_DRAFT_MAX_ENTRIES } from '../../src/shared/ipc'
import { DraftSession, DraftWriter } from '../../src/renderer/stores/queryDraftSession'
import { hasUnsafeJsonNumber } from '../../src/renderer/utils/queryNumbers'
import { buildSimpleDsl } from '../../src/renderer/utils/buildSimpleDsl'

const ctx = { connectionId: 'local', resourceName: 'a', queryLanguage: 'elasticsearch-dsl', kind: 'dsl' } as const
const batch: QueryDraftBatch = { ...ctx, editors: [
  { id: '1', title: '第一个', dsl: '{\r\n\t"query": ', targetName: 'c', active: true },
  { id: '2', title: '第二个', dsl: '{}', targetName: 'a', active: false }
] }
const saved = { success: true, data: { saved: 1, omitted: 0, evicted: 0 } }

afterEach(() => vi.useRealTimers())

describe('session drafts', () => {
  it('keeps A and C independent across owners, connections, languages and editor types', () => {
    const session = new DraftSession()
    expect(session.remember(ctx, batch.editors)).toBe(true)
    for (const other of [
      { ...ctx, resourceName: 'c' }, { ...ctx, connectionId: 'staging' },
      { ...ctx, kind: 'simple' as const }, { ...ctx, kind: 'solr' as const, queryLanguage: 'solr' as const }
    ]) expect(session.get(other)).toBeUndefined()
    session.remember({ ...ctx, resourceName: 'b' }, batch.editors.slice(1))
    expect(session.get(ctx)).toEqual(batch.editors)
    session.remember(ctx, batch.editors.slice(0, 1))
    expect(session.get(ctx)).toHaveLength(1)
  })

  it('evicts older groups and never resurrects a stale revision in place of an oversized edit', () => {
    const session = new DraftSession()
    session.remember(ctx, batch.editors)
    for (let n = 0; n < QUERY_DRAFT_MAX_ENTRIES; n++) {
      session.remember({ ...ctx, resourceName: String(n) }, [batch.editors[0]])
    }
    expect(session.get(ctx)).toBeUndefined()
    session.remember(ctx, batch.editors)
    expect(session.remember(ctx, [{ ...batch.editors[0], dsl: '测'.repeat(800_000) }])).toBe(false)
    expect(session.get(ctx)).toBeUndefined()
  })

  it('merges retained tabs on first opt-in but never revives tabs already closed in the session', () => {
    const session = new DraftSession()
    const local = [{ ...batch.editors[0], id: 'local' }]
    session.remember(ctx, local)
    const group = session.resume(ctx, batch.editors)
    expect(group.editors.map(tab => [tab.id, tab.active])).toEqual([['1', false], ['2', false], ['local', true]])
    session.remember(ctx, local, JSON.stringify(local), true)
    session.remember(ctx, [{ ...local[0], dsl: 'edited while disabled' }])
    expect(session.resume(ctx, batch.editors).editors).toMatchObject([{ id: 'local', dsl: 'edited while disabled' }])
  })

  it('retains failed and omitted outcomes after unmount and retries without acknowledging newer edits', async () => {
    const session = new DraftSession()
    session.remember(ctx, batch.editors)
    await expect(session.save(batch, async () => { throw new Error('disk') })).rejects.toThrow()
    expect(session.resume(ctx, []).state).toBe('failed')
    await session.save(batch, async () => ({ ...saved, data: { ...saved.data, omitted: 1 } }))
    expect(session.resume(ctx, []).state).toBe('omitted')
    const late = session.save(batch, async () => saved)
    const newer = { ...batch, editors: batch.editors.slice(0, 1) }
    session.remember(ctx, newer.editors)
    await late
    expect(session.resume(ctx, []).state).toBe('modified')
    await session.save(newer, async () => saved)
    expect(session.resume(ctx, []).state).toBe('saved')
  })

  it('coalesces edits and flushes the entire latest ordered group on immediate navigation', async () => {
    vi.useFakeTimers()
    const save = vi.fn(async () => saved)
    const writer = new DraftWriter(save, vi.fn())
    writer.schedule(batch)
    await vi.advanceTimersByTimeAsync(490)
    expect(save).not.toHaveBeenCalled()
    const afterClose = { ...batch, editors: batch.editors.slice(0, 1) }
    writer.schedule(afterClose)
    await writer.flush()
    await writer.flush()
    await vi.advanceTimersByTimeAsync(1000)
    expect(save).toHaveBeenCalledTimes(1)
    expect(save).toHaveBeenCalledWith(afterClose)
  })

  it('ignores late IPC completions, reports omissions and can revoke an unflushed write', async () => {
    vi.useFakeTimers()
    let release!: (value: ApiResponse<QueryDraftSaveResult>) => void
    const delayed = new Promise<ApiResponse<QueryDraftSaveResult>>(resolve => { release = resolve })
    const save = vi.fn().mockReturnValueOnce(delayed).mockResolvedValueOnce({
      success: true, data: { saved: 0, omitted: 1, evicted: 0 }
    })
    const report = vi.fn()
    const writer = new DraftWriter(save, report)
    writer.schedule(batch)
    const first = writer.flush()
    writer.schedule(batch)
    await vi.advanceTimersByTimeAsync(500)
    expect(report).toHaveBeenLastCalledWith(expect.stringContaining('敏感'), true)
    release(saved)
    await first
    expect(report).toHaveBeenLastCalledWith(expect.stringContaining('敏感'), true)
    writer.schedule(batch)
    writer.cancel()
    await vi.advanceTimersByTimeAsync(1500)
    expect(save).toHaveBeenCalledTimes(2)
  })

  it('never reports success or leaks arbitrary errors after a rejected IPC write', async () => {
    const report = vi.fn()
    const writer = new DraftWriter(async () => { throw new Error('private path') }, report)
    writer.schedule(batch)
    await writer.flush()
    expect(report).toHaveBeenLastCalledWith(expect.stringContaining('失败'), true)
    expect(JSON.stringify(report.mock.calls)).not.toContain('private path')
  })
})

describe('numbers in queries', () => {
  it.each(['9007199254740993', '-9007199254740993', '9.1e17', '1e400', '1e-400', '1.0000000000000001'])('detects unsafe literals %s', token => {
    expect(hasUnsafeJsonNumber('{"id":' + token + '}')).toBe(true)
  })

  it('skips strings with escapes and safe numbers', () => {
    expect(hasUnsafeJsonNumber('[-1.2300, 1.100e1, 0.0, 1e-3, 1200e-5]')).toBe(false)
    expect(hasUnsafeJsonNumber(JSON.stringify({ id: '"9007199254740993', safe: [0.1, -20, Number.MAX_SAFE_INTEGER] }))).toBe(false)
  })

  it.each(['000777', '9007199254740993', '-00001'])('keeps the term %s as a string', value => {
    expect(buildSimpleDsl('sku', 'term', value)).toEqual({ query: { term: { sku: value } } })
  })
})

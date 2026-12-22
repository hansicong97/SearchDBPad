import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { App as AntdApp } from 'antd'
import { afterEach, describe, expect, it, vi } from 'vitest'
import App from '../../src/renderer/App'
import AppSidebar from '../../src/renderer/components/AppSidebar'
import { useConnectionStore } from '../../src/renderer/stores/connection.store'
import {
  selectReadyCapabilities,
  workspaceActions
} from '../../src/renderer/utils/workspaceCapabilities'
import { emptySearchEngineCapabilities, type SearchConnection } from '../../src/shared/searchEngine'

vi.mock('../../src/renderer/components/AppSidebar', () => ({ default: vi.fn(() => null) }))
vi.mock('../../src/renderer/components/ConnectionForm', () => ({ default: () => null }))
vi.mock('../../src/renderer/components/ConnectionFolderModal', () => ({ default: () => null }))
vi.mock('../../src/renderer/pages/WorkspacePage', () => ({ default: () => null }))

const supported = {
  ...emptySearchEngineCapabilities(),
  indexManagement: true, indices: true, openCloseIndex: true, indexTemplates: true,
  aliases: true, shardManagement: true, maintenance: true,
  schema: true, mappings: true, settings: true,
  documentQuery: true, simpleQuery: true, dslQuery: true, documentWrite: true,
  bulkTransfer: true, importExport: true
}

describe('workspace capability gates', () => {
  it.each([
    { activeConnectionId: null },
    { capabilities: null },
    { capabilitiesLoading: true },
    { capabilitiesError: 'probe failed' }
  ])('ignores unavailable or stale capabilities with %o', (overrides) => {
    const ready = selectReadyCapabilities({
      activeConnectionId: 'a', capabilities: supported,
      capabilitiesLoading: false, capabilitiesError: null, ...overrides
    })
    expect(ready).toBeNull()
    const { tabs, ...actions } = workspaceActions(ready)
    expect([...Object.values(tabs), ...Object.values(actions)].every(value => value === false)).toBe(true)
  })

  it('retains supported actions after a successful probe', () => {
    const ready = selectReadyCapabilities({
      activeConnectionId: 'a', capabilities: supported,
      capabilitiesLoading: false, capabilitiesError: null
    })
    const { tabs, ...actions } = workspaceActions(ready, 'opensearch')
    expect([...Object.values(tabs), ...Object.values(actions)].every(Boolean)).toBe(true)
  })

  it('requires management as well as the individual operation flags', () => {
    const withoutManagement = workspaceActions({ ...supported, indexManagement: false })
    expect(withoutManagement).toMatchObject({
      canManageTemplates: false, canManageIndexes: false, canOpenCloseIndexes: false,
      canEditMapping: false, canEditSettings: false,
      tabs: { alias: false, shards: false, maintenance: false, settings: false, mapping: true }
    })
    const managementOnly = workspaceActions({ ...emptySearchEngineCapabilities(), indexManagement: true })
    expect(managementOnly).toMatchObject({
      canManageTemplates: false, canManageIndexes: false, canOpenCloseIndexes: false,
      tabs: { alias: false, shards: false, maintenance: false }
    })
  })

  it.each(['bulkTransfer', 'importExport'] as const)('requires %s for both transfers', (missing) => {
    const { tabs } = workspaceActions({ ...supported, [missing]: false })
    expect(tabs).toMatchObject({ import: false, export: false })
  })

  it('preserves export and read views while blocking import and editors without writes', () => {
    expect(workspaceActions({ ...supported, documentWrite: false })).toMatchObject({
      canEditMapping: false, canEditSettings: false,
      tabs: { import: false, export: true, mapping: true, settings: true }
    })
  })

  it('requires document query and schema for their respective detail views', () => {
    const { tabs } = workspaceActions({ ...supported, documentQuery: false, schema: false })
    expect(tabs).toMatchObject({
      documents: false, simple: false, query: false, fields: false, mapping: false
    })
  })

  it('keeps Solr native queries, schema and transfers available independently of index management', () => {
    const actions = workspaceActions({
      ...emptySearchEngineCapabilities(),
      documentQuery: true, documentWrite: true, schema: true, bulkTransfer: true, importExport: true
    }, 'solr')
    expect(actions.canManageTemplates).toBe(false)
    expect(actions.tabs).toMatchObject({
      documents: true, simple: true, query: false, fields: true, mapping: false,
      settings: false, import: true, export: true
    })
  })
})

describe('saved connection row test', () => {
  afterEach(() => {
    vi.unstubAllGlobals()
    useConnectionStore.setState({ lastTestResult: null })
  })

  it('reports an unreachable server as a failed test even when IPC succeeds', async () => {
    const test = vi.fn().mockResolvedValue({ success: true, data: { reachable: false, message: '未能连接' } })
    vi.stubGlobal('window', { searchApi: { connections: { test } } })
    const result = await useConnectionStore.getState().test({
      name: 'fixture', url: 'http://example.invalid', authType: 'none', engineType: 'opensearch'
    })
    expect(result).toEqual({ ok: false, error: '未能连接' })
    expect(useConnectionStore.getState().lastTestResult).toBeNull()
  })

  it.each(['solr', 'opensearch', 'elasticsearch', undefined] as const)(
    'forwards the saved engine %s through the sidebar callback',
    async (engineType) => {
      // A Node render has no mounted Ant Design notification host.
      const useApp = AntdApp.useApp
      vi.spyOn(AntdApp, 'useApp').mockImplementation(() => {
        const context = useApp()
        return { ...context, message: { ...context.message, success: vi.fn() } }
      })
      const html = renderToStaticMarkup(createElement(App))
      expect(html).not.toContain('Phase 10')
      const test = vi.fn().mockResolvedValue({ success: true, data: { reachable: true } })
      vi.stubGlobal('window', { searchApi: { connections: { test } } })
      const { onTest } = vi.mocked(AppSidebar).mock.calls[0][0]
      await onTest({
        id: 'a', name: 'fixture', url: 'http://example.invalid', authType: 'none',
        engineType, createdAt: '', updatedAt: ''
      } as SearchConnection)
      expect(test).toHaveBeenCalledWith(expect.objectContaining({
        id: 'a', engineType: engineType ?? 'elasticsearch'
      }))
    }
  )
})

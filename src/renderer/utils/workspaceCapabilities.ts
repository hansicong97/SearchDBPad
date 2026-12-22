import type { SearchEngineCapabilities, SearchEngineType } from '@shared/searchEngine'
import type { useWorkspaceStore } from '../stores/workspace.store'

type CapabilityProbe = Pick<
  ReturnType<typeof useWorkspaceStore.getState>,
  'activeConnectionId' | 'capabilities' | 'capabilitiesLoading' | 'capabilitiesError'
>

// A refresh retains the previous result until the new probe settles.
export function selectReadyCapabilities(state: CapabilityProbe): SearchEngineCapabilities | null {
  if (!state.activeConnectionId || state.capabilitiesLoading || state.capabilitiesError !== null) {
    return null
  }
  return state.capabilities
}

export function workspaceActions(
  capabilities: SearchEngineCapabilities | null,
  engineType?: SearchEngineType
) {
  const manage = capabilities?.indexManagement === true
  const query = capabilities?.documentQuery === true
  const write = capabilities?.documentWrite === true
  const transfer = capabilities?.bulkTransfer === true && capabilities.importExport === true
  const mapping = capabilities?.schema === true && capabilities.mappings === true
  const settings = manage && capabilities.settings === true

  return {
    canManageTemplates: manage && capabilities.indexTemplates === true,
    canManageIndexes: manage && capabilities.indices === true,
    canOpenCloseIndexes: manage && capabilities.openCloseIndex === true,
    canEditMapping: mapping && manage && write,
    canEditSettings: settings && write,
    tabs: {
      documents: query,
      // Solr uses the simple panel for its native document query.
      simple: query && (engineType === 'solr' || capabilities.simpleQuery === true),
      query: query && capabilities.dslQuery === true,
      fields: capabilities?.schema === true,
      mapping,
      settings,
      alias: manage && capabilities.aliases === true,
      shards: manage && capabilities.shardManagement === true,
      maintenance: manage && capabilities.maintenance === true,
      export: transfer,
      import: transfer && write
    }
  }
}

/**
 * The active connection workspace.
 *
 * This page keeps the existing store subscriptions and child panels intact,
 * while giving the renderer shell a clearer environment header and a calmer
 * empty state.
 */

import { useCallback, useEffect, useState } from 'react'
import { Alert, App as AntdApp, Button, Tag, Typography } from 'antd'
import {
  DatabaseOutlined,
  ReloadOutlined,
  SnippetsOutlined
} from '@ant-design/icons'
import ClusterInfoCard from '../components/ClusterInfoCard'
import IndexDetailPanel from '../components/IndexDetailPanel'
import IndexList from '../components/IndexList'
import TemplatePanel from '../components/TemplatePanel'
import { useConnectionStore } from '../stores/connection.store'
import { useWorkspaceStore } from '../stores/workspace.store'
import { selectReadyCapabilities, workspaceActions } from '../utils/workspaceCapabilities'

const { Text, Title } = Typography

type EnvironmentTone = 'ready' | 'syncing' | 'warning' | 'idle'

function environmentState(
  clusterLoading: boolean,
  serverInfoLoading: boolean,
  clusterError: string | null,
  serverInfoError: string | null,
  health: string | undefined
): { label: string; tone: EnvironmentTone } {
  if (clusterLoading || serverInfoLoading) {
    return { label: '同步中', tone: 'syncing' }
  }
  if (clusterError || serverInfoError) {
    return { label: '检查连接', tone: 'warning' }
  }
  if (health === 'green') return { label: '集群健康', tone: 'ready' }
  if (health === 'yellow') return { label: '集群警告', tone: 'warning' }
  if (health === 'red') return { label: '集群异常', tone: 'warning' }
  return { label: '等待状态', tone: 'idle' }
}

// Unmount the entire template flow on a connection switch or capability loss.
function TemplateAction(): JSX.Element {
  const [open, setOpen] = useState(false)
  return (
    <>
      <Button
        className="workspace-action"
        icon={<SnippetsOutlined />}
        onClick={() => setOpen(true)}
      >
        索引模板
      </Button>
      <TemplatePanel open={open} onClose={() => setOpen(false)} />
    </>
  )
}

export default function WorkspacePage(): JSX.Element {
  const { message } = AntdApp.useApp()

  const activeId = useWorkspaceStore((s) => s.activeConnectionId)
  const refreshAll = useWorkspaceStore((s) => s.refreshAll)
  const clusterInfo = useWorkspaceStore((s) => s.clusterInfo)
  const clusterHealth = useWorkspaceStore((s) => s.clusterHealth)
  const clusterLoading = useWorkspaceStore((s) => s.clusterLoading)
  const indicesLoading = useWorkspaceStore((s) => s.indicesLoading)
  const clusterError = useWorkspaceStore((s) => s.clusterError)
  const indicesError = useWorkspaceStore((s) => s.indicesError)
  const selectedIndex = useWorkspaceStore((s) => s.selectedIndex)
  const selectIndex = useWorkspaceStore((s) => s.selectIndex)
  const mappingError = useWorkspaceStore((s) => s.mappingError)
  const mappingLoading = useWorkspaceStore((s) => s.mappingLoading)
  const settingsError = useWorkspaceStore((s) => s.settingsError)
  const settingsLoading = useWorkspaceStore((s) => s.settingsLoading)
  const documentError = useWorkspaceStore((s) => s.documentError)
  const documentLoading = useWorkspaceStore((s) => s.documentLoading)
  // DSL errors are scoped to their panel and remain visible inline.
  const simpleError = useWorkspaceStore((s) => s.simpleError)
  const simpleLoading = useWorkspaceStore((s) => s.simpleLoading)

  const serverInfo = useWorkspaceStore((s) => s.serverInfo)
  const serverInfoError = useWorkspaceStore((s) => s.serverInfoError)
  const serverInfoLoading = useWorkspaceStore((s) => s.serverInfoLoading)

  const capabilities = useWorkspaceStore(selectReadyCapabilities)
  const capabilitiesError = useWorkspaceStore(s => s.capabilitiesError)
  const capabilitiesLoading = useWorkspaceStore(s => s.capabilitiesLoading)

  const connections = useConnectionStore((s) => s.connections)
  const activeConnection = connections.find((c) => c.id === activeId) ?? null

  useEffect(() => {
    if (clusterError && !clusterLoading) message.error(clusterError)
  }, [clusterError, clusterLoading, message])
  useEffect(() => {
    if (indicesError && !indicesLoading) message.error(indicesError)
  }, [indicesError, indicesLoading, message])
  useEffect(() => {
    if (mappingError && !mappingLoading) message.error(mappingError)
  }, [mappingError, mappingLoading, message])
  useEffect(() => {
    if (settingsError && !settingsLoading) message.error(settingsError)
  }, [settingsError, settingsLoading, message])
  useEffect(() => {
    if (documentError && !documentLoading) message.error(documentError)
  }, [documentError, documentLoading, message])
  useEffect(() => {
    if (simpleError && !simpleLoading) message.error(simpleError)
  }, [simpleError, simpleLoading, message])
  useEffect(() => {
    if (serverInfoError && !serverInfoLoading) message.error(serverInfoError)
  }, [serverInfoError, serverInfoLoading, message])

  const handleSelectIndex = useCallback(
    (name: string) => selectIndex(name),
    [selectIndex]
  )

  const handleBack = useCallback(() => selectIndex(null), [selectIndex])

  if (!activeId || !activeConnection) {
    return (
      <section className="workspace-shell workspace-shell--empty" aria-labelledby="workspace-empty-title">
        <div className="workspace-empty">
          <div className="workspace-empty__mark" aria-hidden="true">
            <DatabaseOutlined />
          </div>
          <Title id="workspace-empty-title" level={1} className="workspace-empty__title">
            选择一个连接
          </Title>
          <Text type="secondary" className="workspace-empty__description">
            从左侧连接目录打开一个环境，查看集群状态和索引资源。
          </Text>
          <div className="workspace-empty__hints" aria-label="工作区提示">
            <span>集群状态</span>
            <span>索引浏览</span>
            <span>文档查询</span>
          </div>
        </div>
      </section>
    )
  }

  const { canManageTemplates } = workspaceActions(capabilities)
  const refreshing = clusterLoading || indicesLoading || capabilitiesLoading
  const status: { label: string; tone: EnvironmentTone } =
    capabilities && !capabilities.indexManagement && serverInfo && !serverInfoError
      ? { label: '已连接', tone: 'ready' } : environmentState(
    clusterLoading,
    serverInfoLoading,
    clusterError,
    serverInfoError,
    clusterHealth?.status
  )

  return (
    <section className="workspace-shell" aria-labelledby="workspace-title">
      <header className={'workspace-header' + (selectedIndex ? ' workspace-header--detail' : '')}>
        <div className="workspace-heading">
          <div className="workspace-heading__meta">
            <span
              className={`workspace-health workspace-health--${status.tone}`}
              aria-live="polite"
            >
              <span className="status-dot" aria-hidden="true" />
              {status.label}
            </span>
          </div>
          <div className="workspace-heading__title-row">
            <Title id="workspace-title" level={1} className="workspace-title">
              {activeConnection.name}
            </Title>
            <span className="workspace-endpoint" title={activeConnection.url} translate="no">
              {activeConnection.url}
            </span>
          </div>
          <div className="workspace-heading__tags">
            {serverInfo && (
              <Tag
                className="workspace-engine-tag"
                title={`${serverInfo.engineName} ${serverInfo.version} · major=${serverInfo.major} minor=${serverInfo.minor} patch=${serverInfo.patch}`}
              >
                <span translate="no">
                  {serverInfo.engineName} {serverInfo.version}
                </span>
              </Tag>
            )}
            {clusterInfo?.clusterName && (
              <span className="workspace-cluster-name" title={clusterInfo.clusterName}>
                集群 · {clusterInfo.clusterName}
              </span>
            )}
          </div>
        </div>

        <div className="workspace-actions">
          {canManageTemplates && <TemplateAction key={activeId} />}
          <Button
            type="primary"
            className="workspace-action workspace-action--primary"
            icon={<ReloadOutlined />}
            onClick={() => void refreshAll()}
            loading={refreshing}
          >
            刷新
          </Button>
        </div>
      </header>

      {!selectedIndex && capabilities?.indexManagement && (
        <div className="workspace-summary">
          <ClusterInfoCard />
        </div>
      )}
      {!selectedIndex && capabilitiesError && (
        <Alert type="warning" showIcon message="无法读取当前引擎能力，写入已暂停。请检查连接后刷新。" />
      )}

      <div className="workspace-content">
        {selectedIndex ? (
          <IndexDetailPanel
            indexName={selectedIndex}
            engineType={activeConnection.engineType}
            onBack={handleBack}
          />
        ) : (
          <IndexList onSelect={handleSelectIndex} />
        )}
      </div>
    </section>
  )
}

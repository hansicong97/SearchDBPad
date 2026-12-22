/**
 * DSL query panel (V0.3.6 B-2).
 *
 * Tab content for the 查询 entry in `IndexDetailPanel`. The editor
 * area is organised as a list of tabs, each carrying its own
 * (title, target index, DSL body, results, loading, error). This
 * makes it possible to draft several queries in parallel and
 * switch between them without losing context.
 *
 *   - the tab bar lives above the editor; each tab shows a
 *     title (pencil to rename) and a close button
 *   - a 「+ 新建查询」 button at the end of the bar creates
 *     a fresh tab and switches to it
 *   - the active tab's body is a Monaco JSON editor for the
 *     `_search` body, with format / run / 收藏 buttons below
 *   - the result area (took / total / hits / raw response)
 *     is also scoped to the active tab
 *
 * Editor groups restore by connection and owning resource. Each tab retains
 * the target the user actually entered and opens without automatic execution.
 *
 * Importing `./monacoEnv` here ensures Monaco's worker wiring and the
 * local loader config run before the editor mounts.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import {
  App as AntdApp,
  Alert,
  Button,
  Empty,
  Input,
  Popover,
  Skeleton,
  Space,
  Table,
  Tabs,
  Tag,
  Tooltip,
  Typography
} from 'antd'
import type { ColumnsType } from 'antd/es/table'
import {
  CheckCircleOutlined,
  CloseOutlined,
  CodeOutlined,
  EditOutlined,
  PlayCircleOutlined,
  PlusOutlined,
  StarOutlined,
  ThunderboltOutlined,
  HistoryOutlined
} from '@ant-design/icons'
import Editor, { type OnMount } from '@monaco-editor/react'
import JsonView from './JsonView'
import DslFavoriteModal from './DslFavoriteModal'
import QueryTargetFields from './QueryTargetFields'
import QueryHistoryDrawer from './QueryHistoryDrawer'
import { useQueryDrafts } from './QueryStorageControl'
import { hasUnsafeJsonNumber } from '../utils/queryNumbers'
import { useWorkspaceStore } from '../stores/workspace.store'
import { useThemeStore } from '../stores/theme.store'
import type { DocumentHit, DslFavorite, QueryHistoryEntry } from '@shared/ipc'
import type { DslTab } from '../stores/workspace.store'

// Side-effect import — wires Monaco workers + loader config before the
// editor is rendered.
import './monacoEnv'

const { Text } = Typography

const editorOptions = {
  ariaLabel: 'DSL 查询编辑器，按 Ctrl+Enter 执行',
  minimap: { enabled: false },
  fontSize: 13,
  tabSize: 2,
  scrollBeyondLastLine: false,
  automaticLayout: true,
  renderLineHighlight: 'gutter',
  wordWrap: 'on'
} as const

const bindRunCommand: OnMount = (editor, monaco) => {
  editor.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.Enter, () => {
    const state = useWorkspaceStore.getState()
    const current = state.dslTabs.find(tab => tab.id === state.activeDslTabId)
    if (current && !current.loading) void state.runDslTabQuery(current.id)
  })
}

function HitRow({ value }: { value: Record<string, unknown> | null }): JSX.Element {
  if (value === null) {
    return <Text type="secondary">(无文档字段)</Text>
  }
  const pretty = (() => {
    try {
      return JSON.stringify(value, null, 2)
    } catch {
      return String(value)
    }
  })()
  return (
    <pre
      style={{
        background: 'var(--ant-color-bg-layout)',
        border: '1px solid var(--ant-color-border-secondary)',
        borderRadius: 4,
        padding: 8,
        margin: 0,
        maxHeight: 200,
        overflow: 'auto',
        fontSize: 12,
        lineHeight: 1.5,
        fontFamily:
          'ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, monospace',
        whiteSpace: 'pre'
      }}
    >
      {pretty}
    </pre>
  )
}

/** Inline rename popover. The user clicks the pencil icon next to a
 *  tab title; this opens a popover with an Input. Submit on
 *  Enter / blur; cancel on Escape. */
function RenamePopover({
  initial,
  onSubmit,
  onCancel
}: {
  initial: string
  onSubmit: (name: string) => boolean
  onCancel: () => void
}): JSX.Element {
  const [value, setValue] = useState(initial)
  const finished = useRef(false)
  // Keep the input in sync if the underlying tab title changes
  // (e.g. another panel renamed it).
  useEffect(() => {
    setValue(initial)
  }, [initial])
  const submit = (): void => {
    if (finished.current) return
    const trimmed = value.trim()
    if (trimmed && trimmed !== initial) {
      const ok = onSubmit(trimmed)
      if (!ok) return
    }
    finished.current = true
    onCancel()
  }
  return (
    <Space.Compact style={{ width: 220 }}>
      <Input
        autoFocus
        aria-label="查询标签名称"
        autoComplete="off"
        maxLength={128}
        size="small"
        value={value}
        onChange={(e) => setValue(e.target.value)}
        onPressEnter={submit}
        onKeyDown={(e) => {
          if (e.key === 'Escape') { finished.current = true; onCancel() }
        }}
        // Blur acts as confirm — the most common popover pattern.
        onBlur={submit}
      />
    </Space.Compact>
  )
}

export default function DslQueryPanel(): JSX.Element {
  const { message } = AntdApp.useApp()
  const resolvedMode = useThemeStore((s) => s.resolvedMode)
  const activeConnectionId = useWorkspaceStore((s) => s.activeConnectionId)
  const selectedIndex = useWorkspaceStore((s) => s.selectedIndex)
  const dslTabs = useWorkspaceStore((s) => s.dslTabs)
  const activeDslTabId = useWorkspaceStore((s) => s.activeDslTabId)
  const addDslTab = useWorkspaceStore((s) => s.addDslTab)
  const closeDslTab = useWorkspaceStore((s) => s.closeDslTab)
  const selectDslTab = useWorkspaceStore((s) => s.selectDslTab)
  const renameDslTab = useWorkspaceStore((s) => s.renameDslTab)
  const updateDslTabContent = useWorkspaceStore((s) => s.updateDslTabContent)
  const setDslTabIndex = useWorkspaceStore((s) => s.setDslTabIndex)
  const runDslTabQuery = useWorkspaceStore((s) => s.runDslTabQuery)
  const clearDslTab = useWorkspaceStore(s => s.clearDslTab)
  const restore = useWorkspaceStore(s => s.restoreDslTabsFromDrafts)

  // V0.3.5 B-4: favorites modal visibility.
  const [renaming, setRenaming] = useState<string | null>(null)
  const [favoriteOpen, setFavoriteOpen] = useState(false)
  const [historyOpen, setHistoryOpen] = useState(false)
  // `parseError` is scoped to the editor content of the *current*
  // edit — the Monaco editor handles syntax highlighting, but we
  // also surface a parse error as a tag on the run button so the
  // user knows why it's disabled.
  const [parseError, setParseError] = useState<string | null>(null)
  const [showRaw, setShowRaw] = useState<boolean>(false)
  const handleEditorChange = useCallback((value: string | undefined) => {
    if (!activeDslTabId) return
    setParseError(null)
    updateDslTabContent(activeDslTabId, value ?? '')
  }, [activeDslTabId, updateDslTabContent])

  const editors = useMemo(() => dslTabs.map(tab => ({
    id: tab.id, title: tab.title, dsl: tab.dsl, targetName: tab.indexName,
    active: tab.id === activeDslTabId
  })), [dslTabs, activeDslTabId])
  const draft = useQueryDrafts({
    connectionId: activeConnectionId!, resourceName: selectedIndex!,
    queryLanguage: 'elasticsearch-dsl', kind: 'dsl'
  }, editors, restore)

  const activeTab = useMemo<DslTab | null>(() => {
    if (!activeDslTabId) return null
    return dslTabs.find((t) => t.id === activeDslTabId) ?? null
  }, [dslTabs, activeDslTabId])

  /** True only when the editor content is syntactically valid JSON. */
  const activeDsl = activeTab?.dsl
  const isValidJson = useMemo<boolean>(() => {
    if (!activeDsl) return false
    try {
      JSON.parse(activeDsl)
      return true
    } catch {
      return false
    }
  }, [activeDsl])

  const handleAddTab = (): void => {
    if (!selectedIndex) {
      message.warning('请先选择索引后再新建查询')
      return
    }
    addDslTab()
  }

  const handleCloseTab = (id: string): void => {
    closeDslTab(id)
    setParseError(null)
    if (dslTabs.length === 1) addDslTab()
  }

  const handleSelectTab = (id: string): void => {
    setParseError(null)
    setShowRaw(false)
    selectDslTab(id)
  }

  const handleRenameTab = (id: string, name: string): boolean => {
    const ok = renameDslTab(id, name)
    if (!ok) {
      message.error('名称不能为空')
    }
    return ok
  }

  const handleFormat = (): void => {
    if (!activeTab) return
    try {
      const parsed = JSON.parse(activeTab.dsl) as unknown
      if (hasUnsafeJsonNumber(activeTab.dsl)) {
        message.warning('数值超出安全精度，未修改原文。请先为编号加上引号或调整数值。')
        return
      }
      updateDslTabContent(activeTab.id, JSON.stringify(parsed, null, 2))
      setParseError(null)
    } catch {
      setParseError('请检查引号、逗号和括号是否完整，原文已保留。')
      message.error('查询正文不是有效的 JSON')
    }
  }

  const handleRun = async (): Promise<void> => {
    if (!activeTab) return
    try {
      JSON.parse(activeTab.dsl)
    } catch {
      setParseError('请检查引号、逗号和括号是否完整，原文已保留。')
      message.error('查询正文不是有效的 JSON')
      return
    }
    setParseError(null)
    await runDslTabQuery(activeTab.id)
  }

  const handlePickFavorite = (favorite: DslFavorite): void => {
    if (!activeTab) return
    updateDslTabContent(activeTab.id, favorite.dsl)
    setParseError(null)
    message.success(`已加载收藏 "${favorite.name}"`)
  }

  const handleOpenHistoryEntry = (entry: QueryHistoryEntry): void => {
    if (entry.queryOmitted) return
    addDslTab({
      title: entry.title?.trim() || '历史 ' + new Date(entry.startedAt).toLocaleTimeString(),
      indexName: entry.resourceName,
      dsl: entry.dsl ?? JSON.stringify(entry.query, null, 2)
    })
    setParseError(null)
    setHistoryOpen(false)
    message.success('已在新标签打开，尚未执行')
  }

  const hits = activeTab?.results?.hits ?? []

  const tabItems = dslTabs.map((tab) => ({
    key: tab.id,
    label: (
      <span
        // Suppress the global double-click-to-rename hint that some
        // shells display on double-click selection. The actual
        // rename UI is the pencil icon, so this is enough.
        onDoubleClick={(e) => e.stopPropagation()}
        style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}
      >
        <Tooltip title={tab.title} placement="topLeft">
          <Text
            strong={tab.id === activeDslTabId}
            style={{
              maxWidth: 140,
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap'
            }}
          >
            {tab.title}
          </Text>
        </Tooltip>
        {tab.id === activeDslTabId ? (
          <Popover
            trigger="click"
            placement="bottom"
            open={renaming === tab.id}
            onOpenChange={open => setRenaming(open ? tab.id : null)}
            destroyOnHidden
            content={
              <RenamePopover
                initial={tab.title}
                onSubmit={(name) => handleRenameTab(tab.id, name)}
                onCancel={() => setRenaming(null)}
              />
            }
          >
            <Button
              type="text"
              size="small"
              aria-label="重命名查询"
              icon={<EditOutlined />}
              style={{ width: 20, height: 20, padding: 0 }}
              onClick={(e) => e.stopPropagation()}
            />
          </Popover>
        ) : null}
        {dslTabs.length > 1 ? (
          <Button
            type="text"
            size="small"
            aria-label={'关闭查询 ' + tab.title}
            icon={<CloseOutlined />}
            style={{ width: 20, height: 20, padding: 0 }}
            onClick={(e) => {
              e.stopPropagation()
              handleCloseTab(tab.id)
            }}
          />
        ) : null}
      </span>
    ),
    children: null
  }))

  if (!draft.ready) return <Skeleton active />
  const crossIndex = !!activeTab?.indexName.trim() && activeTab.indexName.trim() !== selectedIndex
  return (
    <div className="query-editor-panel">
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          borderBottom: '1px solid var(--ant-color-border-secondary)'
        }}
      >
        <Tabs
          activeKey={activeDslTabId ?? undefined}
          onChange={handleSelectTab}
          items={tabItems}
          size="small"
          tabBarStyle={{ marginBottom: 0, flex: 1, minWidth: 0 }}
          style={{ flex: 1, minWidth: 0 }}
        />
        {draft.control}
        <Tooltip title="新建查询">
          <Button
            type="text"
            size="small"
            aria-label="新建查询"
            icon={<PlusOutlined />}
            onClick={handleAddTab}
            style={{ marginRight: 8 }}
          />
        </Tooltip>
      </div>

      {!activeTab ? (
        <Empty
          image={Empty.PRESENTED_IMAGE_SIMPLE}
          description={
            selectedIndex
              ? '正在准备查询区…'
              : '请先在索引列表中选择一个索引'
          }
        />
      ) : (
        <>
          <div>
            <Space style={{ marginBottom: 8 }} size="small" wrap>
              <Tooltip title={(crossIndex ? '跨索引查询，字段和历史来自 ' : '查询目标 · ') + (activeTab.indexName.trim() || '尚未填写')}>
                <Input
                  size="small"
                  value={activeTab.indexName}
                  onChange={(e) => setDslTabIndex(activeTab.id, e.target.value)}
                  aria-label="执行目标索引"
                  placeholder="目标索引"
                  autoComplete="off"
                  spellCheck={false}
                  maxLength={512}
                  status={!activeTab.indexName.trim() ? 'error' : crossIndex ? 'warning' : undefined}
                  style={{ width: 220 }}
                  prefix={<Text type={crossIndex ? 'warning' : 'secondary'} style={{ fontSize: 12 }}>
                    {crossIndex ? '跨索引' : '目标'}
                  </Text>}
                />
              </Tooltip>
              <QueryTargetFields key={activeTab.indexName.trim()}
                connectionId={activeConnectionId!} target={activeTab.indexName.trim()} />
              <Button
                icon={<CheckCircleOutlined />}
                onClick={handleFormat}
                size="small"
                disabled={!activeTab.dsl.trim()}
              >
                格式化
              </Button>
              <Button
                type="primary"
                icon={<PlayCircleOutlined />}
                onClick={() => void handleRun()}
                disabled={!isValidJson || !activeTab.indexName.trim() || activeTab.loading}
                loading={activeTab.loading}
                size="small"
              >
                执行查询
              </Button>
              {activeTab.loading && (
                <Button size="small" onClick={() => { clearDslTab(activeTab.id); message.info('已停止查询') }}>
                  停止
                </Button>
              )}
              <Button
                icon={<StarOutlined />}
                onClick={() => setFavoriteOpen(true)}
                size="small"
              >
                收藏
              </Button>
              <Button
                icon={<HistoryOutlined />}
                onClick={() => setHistoryOpen(true)}
                disabled={!activeTab.indexName.trim()}
                size="small"
              >
                历史
              </Button>
              <Tag color={isValidJson ? 'success' : 'error'} style={{ margin: 0 }}>
                {isValidJson ? 'JSON 合法' : 'JSON 不合法'}
              </Tag>
            </Space>

            <div
              style={{
                border: '1px solid var(--ant-color-border)',
                borderRadius: 4,
                overflow: 'hidden',
                background: 'var(--ant-color-bg-container)'
              }}
            >
              <Editor
                height="220px"
                defaultLanguage="json"
                value={activeTab.dsl}
                theme={resolvedMode === 'dark' ? 'vs-dark' : 'vs'}
                onChange={handleEditorChange}
                onMount={bindRunCommand}
                options={editorOptions}
              />
            </div>

            {parseError ? (
              <Alert
                type="error"
                showIcon
                style={{ marginTop: 8 }}
                message="JSON 解析失败"
                description={parseError}
              />
            ) : null}
          </div>

          <div style={{ flex: 1, minHeight: 0, overflow: 'auto' }}>
            {activeTab.error ? (
              <Alert
                type="error"
                showIcon
                message="查询失败"
                description={activeTab.error}
              />
            ) : activeTab.loading && !activeTab.results ? (
              <Skeleton active paragraph={{ rows: 6 }} />
            ) : !activeTab.results ? (
              <Empty
                image={Empty.PRESENTED_IMAGE_SIMPLE}
                description="执行一次查询以查看结果"
              />
            ) : (
              <Space direction="vertical" size="middle" style={{ width: '100%' }}>
                <Space size="middle" wrap>
                  <Tag icon={<ThunderboltOutlined />} color="blue">
                    引擎耗时 {activeTab.results.took} ms
                  </Tag>
                  <Tag color="geekblue">
                    命中 {activeTab.results.totalRelation === 'gte' ? '≥ ' : ''}
                    {activeTab.results.total.toLocaleString('en-US')}
                  </Tag>
                  <Tag>本次返回 {hits.length} 条</Tag>
                  <Button
                    size="small"
                    type="link"
                    icon={<CodeOutlined />}
                    onClick={() => setShowRaw((v) => !v)}
                  >
                    {showRaw ? '隐藏原始响应' : '查看原始响应'}
                  </Button>
                </Space>

                {hits.length === 0 ? (
                  <Empty description="没有命中任何文档" />
                ) : (
                  <Table<DocumentHit>
                    rowKey={(record, index) => record.id ?? `hit-${index}`}
                    columns={
                      [
                        {
                          title: 'ID',
                          dataIndex: 'id',
                          key: '_id',
                          width: 220,
                          render: (v: string) => (
                            <Tooltip title={v} placement="topLeft">
                              <Text strong style={{ wordBreak: 'break-all' }}>
                                {v}
                              </Text>
                            </Tooltip>
                          )
                        },
                        {
                          title: '文档字段',
                          dataIndex: 'fields',
                          key: 'fields',
                          render: (_v: unknown, record: DocumentHit) => (
                            <HitRow value={record.fields} />
                          )
                        }
                      ] as ColumnsType<DocumentHit>
                    }
                    dataSource={hits}
                    size="small"
                    pagination={{
                      defaultPageSize: 20,
                      pageSizeOptions: [10, 20, 50, 100],
                      showSizeChanger: true,
                      showTotal: (t) => `共 ${t} 条`
                    }}
                  />
                )}

                {showRaw ? (
                  <div>
                    <Text type="secondary" style={{ fontSize: 12 }}>
                      原始响应
                    </Text>
                    <JsonView data={activeTab.results.raw} maxHeight={320} />
                  </div>
                ) : null}
              </Space>
            )}
          </div>

          {favoriteOpen && (
            <DslFavoriteModal
              open
              currentDsl={activeTab.dsl}
              currentIndexName={activeTab.indexName}
              onClose={() => setFavoriteOpen(false)}
              onSelect={handlePickFavorite}
            />
          )}
          {historyOpen && (
            <QueryHistoryDrawer
              key={activeTab.indexName}
              filter={{ connectionId: activeConnectionId!, resourceName: activeTab.indexName.trim(),
                queryLanguage: 'elasticsearch-dsl', source: 'dsl' }}
              onClose={() => setHistoryOpen(false)}
              onOpenEntry={handleOpenHistoryEntry}
            />
          )}
        </>
      )}
    </div>
  )
}

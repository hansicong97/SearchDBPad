/**
 * Simple query panel (phase 6).
 *
 * Tab content for the 简单查询 entry in `IndexDetailPanel`. Wraps the
 * `(field, operator, value) → DSL` builder in a small form, sends the
 * result to the same `document:search` IPC the document / DSL tabs use,
 * and renders hits in a results table that mirrors phase 5 styling.
 *
 * Editor values are restored per connection and resource. Executions always
 * capture a separate form snapshot, since the generated request can coerce
 * a typed string or omit fields and cannot be reversed losslessly.
 */

import { useMemo, useState } from 'react'
import {
  Alert,
  App,
  Button,
  Empty,
  Form,
  Input,
  Select,
  Skeleton,
  Space,
  Table,
  Tag,
  Tooltip,
  Typography
} from 'antd'
import type { ColumnsType } from 'antd/es/table'
import {
  PlayCircleOutlined,
  ReloadOutlined,
  ThunderboltOutlined,
  HistoryOutlined
} from '@ant-design/icons'
import {
  buildSimpleDsl,
  SIMPLE_OPERATORS,
  type SimpleOperator
} from '../utils/buildSimpleDsl'
import { useWorkspaceStore } from '../stores/workspace.store'
import { useConnectionStore } from '../stores/connection.store'
import QueryHistoryDrawer from './QueryHistoryDrawer'
import { useQueryDrafts } from './QueryStorageControl'
import type { DocumentHit, QueryHistoryEntry, QueryDraftForm } from '@shared/ipc'

const { Text } = Typography

const DEFAULT_OPERATOR: SimpleOperator = 'match'
const DEFAULT_FIELD = ''
const DEFAULT_VALUE = ''
const RESULT_SIZE = 20

function HitSourceCell({
  value
}: {
  value: Record<string, unknown> | null
}): JSX.Element {
  if (value === null) {
    return <Text type="secondary">(无 _source)</Text>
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
        maxHeight: 160,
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

export default function SimpleQueryPanel({ onOpenDsl }: { onOpenDsl: () => void }): JSX.Element {
  const { message } = App.useApp()
  const activeConnectionId = useWorkspaceStore((s) => s.activeConnectionId)
  const selectedIndex = useWorkspaceStore((s) => s.selectedIndex)
  const engineType = useConnectionStore((s) => s.connections.find((c) => c.id === activeConnectionId)?.engineType ?? 'elasticsearch')
  const queryLanguage = engineType === 'solr' ? 'solr' as const : 'elasticsearch-dsl' as const
  const simpleResults = useWorkspaceStore((s) => s.simpleResults)
  const simpleLoading = useWorkspaceStore((s) => s.simpleLoading)
  const simpleError = useWorkspaceStore((s) => s.simpleError)
  const runSimpleQuery = useWorkspaceStore((s) => s.runSimpleQuery)
  const stop = useWorkspaceStore(s => s.stopSimpleQuery)

  const [field, setField] = useState(DEFAULT_FIELD)
  const [operator, setOperator] = useState<SimpleOperator>(DEFAULT_OPERATOR)
  const [value, setValue] = useState(DEFAULT_VALUE)
  const [formError, setFormError] = useState<string | null>(null)
  const [solrQ, setSolrQ] = useState('*:*')
  const [solrFq, setSolrFq] = useState('')
  const [solrSort, setSolrSort] = useState('')
  const [solrStart, setSolrStart] = useState('0')
  const [solrRows, setSolrRows] = useState(String(RESULT_SIZE))
  const [draftId, setDraftId] = useState(() => crypto.randomUUID() as string)
  const [historyOpen, setHistoryOpen] = useState(false)

  const operatorMeta = useMemo(
    () => SIMPLE_OPERATORS.find((o) => o.value === operator),
    [operator]
  )
  const valueRequired = operatorMeta?.requiresValue ?? true

  const handleReset = (): void => {
    stop()
    setField(DEFAULT_FIELD)
    setOperator(DEFAULT_OPERATOR)
    setValue(DEFAULT_VALUE)
    setFormError(null)
    setSolrQ('*:*')
    setSolrFq('')
    setSolrSort('')
    setSolrStart('0')
    setSolrRows(String(RESULT_SIZE))
  }

  const isSolr = engineType === 'solr'
  const form: QueryDraftForm = useMemo(() => isSolr
    ? { q: solrQ, fq: solrFq.split('\n'), sort: solrSort, start: solrStart, rows: solrRows }
    : { field, operator, value },
  [isSolr, solrQ, solrFq, solrSort, solrStart, solrRows, field, operator, value])

  function restoreForm(snapshot: QueryDraftForm): void {
    if ('q' in snapshot && isSolr) {
      setSolrQ(snapshot.q)
      setSolrFq(snapshot.fq.join('\n'))
      setSolrSort(snapshot.sort)
      setSolrStart(snapshot.start)
      setSolrRows(snapshot.rows)
    } else if ('field' in snapshot && !isSolr) {
      setField(snapshot.field)
      setOperator(SIMPLE_OPERATORS.find(o => o.value === snapshot.operator)?.value ?? DEFAULT_OPERATOR)
      setValue(snapshot.value)
    }
  }
  const draft = useQueryDrafts({
    connectionId: activeConnectionId!, resourceName: selectedIndex!,
    kind: isSolr ? 'solr' : 'simple', queryLanguage
  }, [{ id: draftId, active: true, title: isSolr ? 'Solr 查询' : '简单查询', form }], items => {
    const editor = items[0]
    if (editor?.form) {
      setDraftId(editor.id)
      restoreForm(editor.form)
    }
  })

  const handleRun = async (): Promise<void> => {
    if (simpleLoading || !activeConnectionId || !selectedIndex) return
    if (engineType === 'solr') {
      const start = Number(solrStart)
      const rows = Number(solrRows)
      if (!Number.isSafeInteger(start) || start < 0 || !Number.isInteger(rows) || rows < 1 || rows > 10000) {
        setFormError('Solr 的 start 必须是非负整数，rows 必须是 1-10000 的整数')
        return
      }
      const fq = solrFq.split(/\r?\n/).map((v) => v.trim()).filter(Boolean)
      setFormError(null)
      await runSimpleQuery(activeConnectionId, selectedIndex, {
        q: solrQ.trim() || '*:*',
        ...(fq.length ? { fq } : {}),
        ...(solrSort.trim() ? { sort: solrSort.trim() } : {}),
        start,
        rows
      }, 'solr', form)
      return
    }
    // V0.3.9 E-6: when the field name is empty, skip the form
    // builder entirely and run a match_all query so the user can
    // browse every document in the index without first picking a
    // field. We still keep pagination reasonable (RESULT_SIZE)
    // so the response stays scannable.
    let body: Record<string, unknown>
    if (!field.trim()) {
      body = { query: { match_all: {} }, size: RESULT_SIZE }
    } else {
      const built = buildSimpleDsl(field, operator, value)
      if (!built) {
        setFormError('请输入字段名')
        return
      }
      body = built
    }
    if (field.trim() && valueRequired && value.trim() === '') {
      setFormError(`操作符「${operatorMeta?.label ?? operator}」需要查询值`)
      return
    }
    setFormError(null)
    // Errors surface inline (Alert) AND as a toast from
    // WorkspacePage's simpleError effect — no second toast here.
    await runSimpleQuery(activeConnectionId, selectedIndex, body, queryLanguage, form)
  }

  const handleOpenHistoryEntry = (entry: QueryHistoryEntry): void => {
    if (entry.queryOmitted) return
    stop()
    setFormError(null)
    if (entry.form) {
      restoreForm(entry.form)
    } else if (isSolr) {
      const { q, fq, sort, start, rows } = entry.query
      restoreForm({
        q: typeof q === 'string' ? q : '*:*',
        fq: Array.isArray(fq) ? fq.filter((item): item is string => typeof item === 'string') : typeof fq === 'string' ? [fq] : [],
        sort: typeof sort === 'string' ? sort : '',
        start: String(start ?? 0), rows: String(rows ?? RESULT_SIZE)
      })
    } else {
      useWorkspaceStore.getState().addDslTab({
        title: '历史查询', indexName: entry.resourceName, dsl: JSON.stringify(entry.query, null, 2)
      })
      onOpenDsl()
      message.info('旧记录没有表单快照，已在 DSL 标签中打开')
    }
    setHistoryOpen(false)
  }

  const columns: ColumnsType<DocumentHit> = [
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
        <HitSourceCell value={record.fields} />
      )
    }
  ]

  if (!draft.ready) return <Skeleton active />
  const hits = simpleResults?.hits ?? []

  return (
    <div className="query-editor-panel query-editor-panel--simple">
      <Form layout="inline" autoComplete="off" spellCheck={false} className="query-simple-form" onChange={() => {
        setFormError(null)
        if (simpleLoading || simpleResults || simpleError) stop()
      }} onFinish={() => void handleRun()}>
        {engineType === 'solr' ? <>
          <Form.Item label="q" htmlFor="simple-query-q">
            <Input id="simple-query-q" value={solrQ} onChange={(e) => setSolrQ(e.target.value)} placeholder="*:*" style={{ width: 220 }} />
          </Form.Item>
          <Form.Item label="fq" htmlFor="simple-query-fq">
            <Input.TextArea id="simple-query-fq" value={solrFq} onChange={(e) => setSolrFq(e.target.value)} placeholder="每行一个过滤条件" autoSize={{ minRows: 1, maxRows: 4 }} style={{ width: 220 }} />
          </Form.Item>
          <Form.Item label="sort" htmlFor="simple-query-sort"><Input id="simple-query-sort" value={solrSort} onChange={(e) => setSolrSort(e.target.value)} placeholder="score desc" style={{ width: 160 }} /></Form.Item>
          <Form.Item label="start" htmlFor="simple-query-start"><Input id="simple-query-start" value={solrStart} onChange={(e) => setSolrStart(e.target.value)} style={{ width: 80 }} /></Form.Item>
          <Form.Item label="rows" htmlFor="simple-query-rows"><Input id="simple-query-rows" value={solrRows} onChange={(e) => setSolrRows(e.target.value)} style={{ width: 80 }} /></Form.Item>
        </> : <>
        <Form.Item label="字段" htmlFor="simple-query-field">
          <Input id="simple-query-field"
            value={field}
            onChange={(e) => setField(e.target.value)}
            placeholder="username（留空查询全部）"
            style={{ width: 200 }}
            allowClear
          />
        </Form.Item>
        <Form.Item label="操作符" htmlFor="simple-query-operator">
          <Select<SimpleOperator> id="simple-query-operator"
            value={operator}
            onChange={next => { stop(); setOperator(next) }}
            style={{ width: 130 }}
            options={SIMPLE_OPERATORS.map((o) => ({
              value: o.value,
              label: o.label
            }))}
          />
        </Form.Item>
        <Form.Item label="值" htmlFor="simple-query-value">
          <Input id="simple-query-value"
            value={value}
            onChange={(e) => setValue(e.target.value)}
            placeholder={valueRequired ? '查询值' : '该操作符不要求值'}
            style={{ width: 220 }}
            disabled={!valueRequired}
            allowClear
          />
        </Form.Item>
        </>}
        <Form.Item>
          <Space>
            <Button
              type="primary"
              icon={<PlayCircleOutlined />}
              htmlType="submit"
              loading={simpleLoading}
            >
              查询
            </Button>
            <Button
              icon={<ReloadOutlined />}
              onClick={handleReset}
              disabled={simpleLoading}
            >
              重置
            </Button>
            {simpleLoading && <Button onClick={() => { stop(); message.info('已停止查询') }}>停止</Button>}
            <Button icon={<HistoryOutlined />} onClick={() => setHistoryOpen(true)}>
              历史
            </Button>
            {draft.control}
          </Space>
        </Form.Item>
      </Form>

      {formError ? (
        <Alert type="warning" showIcon message={formError} />
      ) : null}

      <div style={{ flex: 1, minHeight: 0, overflow: 'auto' }}>
        {simpleError ? (
          <Alert type="error" showIcon message="查询失败" description={simpleError} />
        ) : simpleLoading && !simpleResults ? (
          <Skeleton active paragraph={{ rows: 6 }} />
        ) : !simpleResults ? (
          <Empty
            image={Empty.PRESENTED_IMAGE_SIMPLE}
            description={engineType === 'solr' ? '填写 Solr q / fq / sort 参数后点击查询' : '填写字段、操作符和值后点击查询（字段留空会查询全部）'}
          />
        ) : (
          <Space direction="vertical" size="middle" style={{ width: '100%' }}>
            <Space size="middle">
              <Tag icon={<ThunderboltOutlined />} color="blue">
                took {simpleResults.took} ms
              </Tag>
              <Tag color="geekblue">
                total {simpleResults.totalRelation === 'gte' ? '≥ ' : ''}
                {simpleResults.total.toLocaleString('en-US')}
              </Tag>
              <Tag>
                本次返回 {hits.length} 条
              </Tag>
            </Space>
            {hits.length === 0 ? (
              <Empty description="没有命中任何文档" />
            ) : (
              <Table<DocumentHit>
                rowKey={(record, index) => record.id ?? `hit-${index}`}
                columns={columns}
                dataSource={hits}
                size="small"
                pagination={false}
              />
            )}
          </Space>
        )}
      </div>
      {historyOpen && (
        <QueryHistoryDrawer
          filter={{ connectionId: activeConnectionId!, resourceName: selectedIndex!, queryLanguage, source: 'simple' }}
          onClose={() => setHistoryOpen(false)}
          onOpenEntry={handleOpenHistoryEntry}
        />
      )}
    </div>
  )
}

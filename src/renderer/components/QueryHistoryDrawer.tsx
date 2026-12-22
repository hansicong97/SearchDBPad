import { useEffect, useRef, useState } from 'react'
import { Alert, Button, Drawer, Empty, List, Popconfirm, Space, Tag, Typography } from 'antd'
import { DeleteOutlined, ReloadOutlined } from '@ant-design/icons'
import type { QueryHistoryEntry, QueryHistoryListRequest, QueryHistoryStatus } from '@shared/ipc'

const status: Record<QueryHistoryStatus, [string, string]> = {
  running: ['执行中', 'processing'], success: ['成功', 'success'], failed: ['失败', 'error'],
  cancelled: ['已取消', 'default'], interrupted: ['已中断', 'warning']
}

interface Props {
  filter: QueryHistoryListRequest
  onClose: () => void
  onOpenEntry: (entry: QueryHistoryEntry) => void
}

/** Each open drawer owns its scope and sequence. Closing or switching context
 * unmounts the list, so an older request cannot expose another target's rows. */
export default function QueryHistoryDrawer({ filter, onClose, onOpenEntry }: Props): JSX.Element {
  const [context] = useState(filter)
  const [entries, setEntries] = useState<QueryHistoryEntry[]>([])
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState('')
  const [clearIds, setClearIds] = useState<string[] | null>(null)
  const [refresh, setRefresh] = useState(0)
  const epoch = useRef(0)
  const reload = (): void => setRefresh(n => n + 1)

  useEffect(() => {
    const current = ++epoch.current
    let timer: ReturnType<typeof setTimeout> | undefined
    async function load(): Promise<void> {
      const result = await window.searchApi.queryHistory.list(context).catch(() => null)
      if (current !== epoch.current) return
      setLoading(false)
      if (!result?.success || !result.data) {
        setError(result?.error?.message ?? '读取历史失败，请重试')
        return
      }
      setEntries(result.data)
      setError('')
      if (result.data.some(entry => entry.status === 'running')) timer = setTimeout(load, 1200)
    }
    void load()
    return () => { epoch.current++; clearTimeout(timer) }
  }, [context, refresh])

  async function remove(ids: string[], single = false): Promise<void> {
    epoch.current++
    setLoading(true)
    try {
      const api = window.searchApi.queryHistory
      const result = single
        ? await api.delete({ ...context, id: ids[0] })
        : await api.clear({ ...context, ids })
      if (!result.success) { setError(result.error?.message ?? '删除失败'); return }
      setEntries(old => old.filter(row => !ids.includes(row.id)))
      reload()
    } catch { setError('删除失败，请重试') }
    finally { setLoading(false) }
  }

  const label = context.queryLanguage === 'solr' ? 'Solr' : context.source === 'dsl' ? 'DSL' : '简单查询'
  return (
    <Drawer open rootClassName="query-history-drawer" title="查询历史" onClose={onClose} width={480}
      extra={<Space>
        <Button icon={<ReloadOutlined />} type="text" aria-label="刷新历史" onClick={reload} disabled={loading} />
        <Popconfirm
          title={'清空「' + context.resourceName + '」的 ' + (clearIds?.length ?? entries.length) + ' 条' + label + '历史？'}
          description="只删除打开确认框时列出的记录，无法撤销。"
          okText="确认清空" okButtonProps={{ danger: true }} cancelText="取消"
          onOpenChange={open => setClearIds(open ? entries.map(row => row.id) : null)}
          onConfirm={() => clearIds?.length ? remove(clearIds) : undefined}>
          <Button size="small" danger disabled={loading || !entries.length}>清空</Button>
        </Popconfirm>
      </Space>}>
      <Typography.Paragraph type="secondary">{context.resourceName} · {label} · 打开后不会自动执行</Typography.Paragraph>
      {error && <Alert type="error" showIcon message={error} />}
      <List loading={loading} dataSource={entries} rowKey="id"
        locale={{ emptyText: <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="暂无查询历史" /> }}
        renderItem={entry => {
          const [text, color] = status[entry.status]
          const stats = entry.total === undefined ? '' :
            ' · 命中 ' + (entry.totalRelation === 'gte' ? '≥ ' : '') + entry.total
          return (
            <List.Item actions={[
              <Button key="open" type="link" size="small" disabled={!!entry.queryOmitted}
                onClick={() => onOpenEntry(entry)}>{entry.queryOmitted ? '仅摘要' : '打开'}</Button>,
              <Popconfirm key="delete" title="删除这条历史记录？" okText="删除" cancelText="取消"
                onConfirm={() => remove([entry.id], true)}>
                <Button type="text" danger size="small" aria-label="删除历史记录" icon={<DeleteOutlined />} />
              </Popconfirm>
            ]}>
              <List.Item.Meta
                title={<Space size={6}>
                  <Typography.Text ellipsis style={{ maxWidth: 168 }}>{entry.form && 'field' in entry.form && entry.form.field.trim()
                    ? entry.form.field + ' · ' + entry.form.operator : entry.title || entry.resourceName}</Typography.Text>
                  <Tag color={color}>{text}</Tag>
                </Space>}
                description={<>
                  {new Date(entry.startedAt).toLocaleString('zh-CN')}{stats}
                  {entry.clientDurationMs !== undefined && <div>耗时 {entry.clientDurationMs} ms</div>}
                </>} />
            </List.Item>
          )
        }} />
    </Drawer>
  )
}


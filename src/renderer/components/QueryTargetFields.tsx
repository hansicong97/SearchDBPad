import { memo, useState } from 'react'
import { Alert, Button, Empty, Input, Popover, Skeleton, Typography } from 'antd'
import { ProfileOutlined } from '@ant-design/icons'
import type { SearchSchemaResult } from '@shared/searchEngine'
import { useWorkspaceStore } from '../stores/workspace.store'
import { selectReadyCapabilities } from '../utils/workspaceCapabilities'

/** Keyed by the actual destination. A manual lookup must never replace the
 * owning resource's schema in the workspace or run when a tab is restored. */
export default memo(function QueryTargetFields({ connectionId, target }: {
  connectionId: string
  target: string
}): JSX.Element | null {
  const capabilities = useWorkspaceStore(selectReadyCapabilities)
  const [fields, setFields] = useState<SearchSchemaResult['fields']>()
  const [error, setError] = useState(false)
  const [filter, setFilter] = useState('')
  const [loading, setLoading] = useState(false)
  if (!capabilities?.schema) return null

  async function load(): Promise<void> {
    if (loading || !target) return
    setLoading(true)
    setError(false)
    const result = await window.searchApi.searchEngine.schema({ connectionId, resourceName: target }).catch(() => null)
    setLoading(false)
    if (!result?.success || !result.data || result.data.resourceName !== target ||
        result.data.connectionId !== connectionId) {
      setError(true)
      return
    }
    setFields(result.data.fields)
  }

  const text = filter.trim().toLowerCase()
  const matching = text ? fields?.filter(field => field.name.toLowerCase().includes(text)) : fields
  return (
    <Popover trigger="click" placement="bottomLeft" onOpenChange={open => {
      if (open && !fields) void load()
    }} content={
      <div className="query-target-fields">
        <Typography.Text strong style={{ overflowWrap: 'anywhere' }}>{target}</Typography.Text>
        {loading ? <Skeleton active paragraph={{ rows: 2 }} /> : error ? (
          <Alert type="warning" message="未能读取字段，仍可手写查询"
            action={<Button size="small" onClick={() => void load()}>重试</Button>} />
        ) : (
          <>
            <Input size="small" aria-label="筛选目标字段" placeholder="筛选字段" value={filter}
              autoComplete="off" spellCheck={false} onChange={event => setFilter(event.target.value)} allowClear />
            {matching?.length ? (
              <ul>
                {matching.slice(0, 60).map(field => <li key={field.name}>
                  <code>{field.name}</code>
                  <Typography.Text type="secondary">{field.type || '—'}</Typography.Text>
                </li>)}
              </ul>
            ) : <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={text ? '没有匹配字段' : '暂无字段'} />}
            {matching && matching.length > 60 &&
              <Typography.Text type="secondary">显示前 60 个，共 {matching.length} 个。输入关键词可筛选。</Typography.Text>}
          </>
        )}
      </div>
    }>
      <Button size="small" icon={<ProfileOutlined />} disabled={!target}>目标字段</Button>
    </Popover>
  )
})

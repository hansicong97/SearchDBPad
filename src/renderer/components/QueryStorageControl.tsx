import { memo, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Alert, App, Button, Checkbox, Modal, Radio, Space, Switch, Typography } from 'antd'
import { LockOutlined, SaveOutlined, WarningOutlined } from '@ant-design/icons'
import { create } from 'zustand'
import type {
  QueryConfigureRequest, QueryDraftContext, QueryEditorState, QueryPreferences
} from '@shared/ipc'
import { DraftWriter, draftSession } from '../stores/queryDraftSession'
import { useConnectionStore } from '../stores/connection.store'

const usePreferences = create<{
  rows: Map<string, QueryPreferences>
  publish: (value: QueryPreferences) => void
}>((set) => ({
  rows: new Map(),
  publish: value => set(state => ({ rows: new Map(state.rows).set(value.connectionId, value) }))
}))

const sessionOnly = '仅本次会话，重启后不恢复'

/** The panel is keyed by connection, resource, language and kind. The same
 * settings apply to DSL and simple editors on this connection. */
export function useQueryDrafts(
  context: QueryDraftContext,
  editors: QueryEditorState[],
  restore: (items: QueryEditorState[], replacePlaceholder: boolean) => void
) {
  const [ctx] = useState(context)
  const [ready, setReady] = useState(false)
  const [reload, setReload] = useState(0)
  const [readError, setReadError] = useState('')
  const [status, setStatus] = useState({ message: sessionOnly, warning: false })
  const prefs = usePreferences(state => state.rows.get(ctx.connectionId))
  const [writer] = useState(() => new DraftWriter(
    batch => draftSession.save(batch, data => window.searchApi.queryWorkbench.save(data)),
    (message, warning) => setStatus(last => last.message === message && last.warning === warning
      ? last : { message, warning })
  ))
  const previous = useRef<{ signature: string; persist: boolean }>()
  // A legacy form replay can create a DSL tab before the lazy panel mounts.
  // Treat a pre-existing tab absent from the saved group as a real edit.
  const initialDsl = useRef(ctx.kind === 'dsl' ? editors : [])
  const syncOnLoad = useRef(false)
  const sawDisk = useRef(false)
  const edited = useRef(false)
  const deferredOptIn = useRef(false)
  const restoreRef = useRef(restore)
  restoreRef.current = restore

  useEffect(() => {
    let disposed = false
    const before = usePreferences.getState().rows.get(ctx.connectionId)
    async function load(): Promise<void> {
      const result = await window.searchApi.queryWorkbench.load(ctx).catch(() => null)
      if (disposed) return
      const snapshot = result?.success ? result.data : undefined
      if (!snapshot) {
        setReadError(result?.error?.message ?? '读取本地草稿失败，本次编辑不会覆盖原文件')
      } else {
        const store = usePreferences.getState()
        // A simultaneous policy change wins over a slower load.
        const current = store.rows.get(ctx.connectionId)
        if (current === before) store.publish(snapshot.preferences)
        else if (current?.persistDrafts !== snapshot.preferences.persistDrafts) {
          setReload(n => n + 1)
          return
        }
        if (snapshot.preferences.persistDrafts) {
          sawDisk.current = true
          setStatus({ message: snapshot.drafts.length ? '本地草稿' : '本地保存已开启', warning: false })
        }
      }
      const group = draftSession.resume(ctx, snapshot?.drafts ?? [])
      const added = initialDsl.current.some(tab => !group.editors.some(row => row.id === tab.id))
      if (group.state === 'omitted' && snapshot?.preferences.persistDrafts) {
        setStatus({ message: '敏感草稿仅本次会话可用', warning: true })
      }
      syncOnLoad.current = added || (!!snapshot?.preferences.persistDrafts &&
        (group.state === 'modified' || group.state === 'failed'))
      // On opt-in, replace an untouched default tab with the retained group.
      // Locally edited groups and new legacy replays must survive the merge.
      restoreRef.current(group.editors, reload > 0 && !group.state && !added)
      initialDsl.current = []
      previous.current = undefined
      setReady(true)
    }
    void load()
    const flush = (): void => { void writer.flush() }
    window.addEventListener('beforeunload', flush)
    return () => {
      disposed = true
      window.removeEventListener('beforeunload', flush)
      flush()
    }
  }, [ctx, writer, reload])

  useLayoutEffect(() => {
    if (!ready) return
    const persist = !!prefs?.persistDrafts && !readError
    const signature = JSON.stringify(editors)
    const old = previous.current
    if (old && old.signature === signature && old.persist === persist) return
    previous.current = { signature, persist }
    // Never overwrite a saved group with the placeholder shown during load.
    if (!old && !syncOnLoad.current) return
    if (old?.signature !== signature) edited.current = true
    if (old && persist && (!old.persist || deferredOptIn.current)) {
      // Wait for retained drafts before accepting any replacement writes.
      // Edited content may exceed the session limit or have been evicted.
      // In that case protect the mounted editor until it fits again.
      writer.cancel()
      if (edited.current && !draftSession.remember(ctx, editors, signature, sawDisk.current)) {
        deferredOptIn.current = true
        setStatus({ message: '草稿超出容量限制，切换前请先复制内容', warning: true })
        return
      }
      deferredOptIn.current = false
      setReady(false)
      setReload(n => n + 1)
      return
    }
    if (old?.signature === signature && !persist) {
      writer.cancel()
      setStatus({ message: sessionOnly, warning: false })
      return
    }
    if (!draftSession.remember(ctx, editors, signature, sawDisk.current)) {
      writer.cancel()
      setStatus({ message: '草稿超出容量限制，切换前请先复制内容', warning: true })
      return
    }
    if (persist) writer.schedule({ ...ctx, editors })
    else {
      writer.cancel()
      // A synchronous layout update here otherwise re-renders the entire
      // editor on every keystroke and target change, even in session mode.
      if (status.message !== sessionOnly || status.warning) setStatus({ message: sessionOnly, warning: false })
    }
  }, [ctx, editors, prefs?.persistDrafts, readError, ready, status, writer])

  return {
    ready,
    control: <QueryStorageControl
      preferences={prefs ?? { connectionId: ctx.connectionId, history: 'summary', persistDrafts: false }}
      status={status} readError={readError}
    />
  }
}

const QueryStorageControl = memo(function QueryStorageControl({ preferences, status, readError }: {
  preferences: QueryPreferences
  status: { message: string; warning: boolean }
  readError: string
}): JSX.Element {
  const { message, modal } = App.useApp()
  const connection = useConnectionStore(s => s.connections.find(c => c.id === preferences.connectionId))
  const [open, setOpen] = useState(false)
  const [saving, setSaving] = useState(false)
  const [config, setConfig] = useState<QueryConfigureRequest>(preferences)
  const warning = !!readError || status.warning

  const save = async (request: QueryConfigureRequest): Promise<void> => {
    setSaving(true)
    try {
      const result = await window.searchApi.queryWorkbench.configure(request)
      if (!result.success || !result.data) {
        message.error(result.error?.message ?? '保存设置失败')
        return
      }
      usePreferences.getState().publish(result.data)
      setOpen(false)
    } catch {
      message.error('保存设置失败，原有策略保持不变')
    } finally {
      setSaving(false)
    }
  }
  const confirm = async (): Promise<void> => {
    if (!config.removeDrafts && !config.removeHistory) return save(config)
    setSaving(true)
    const preview = await window.searchApi.queryWorkbench.previewCleanup({ connectionId: config.connectionId }).catch(() => null)
    setSaving(false)
    if (!preview?.success || !preview.data) {
      message.error(preview?.error?.message ?? '读取清理范围失败，设置未变更')
      return
    }
    const cleanup = preview.data
    const scope = [config.removeDrafts && cleanup.drafts.length + ' 条本地草稿',
      config.removeHistory && cleanup.historyIds.length + ' 条历史记录'].filter(Boolean).join('和')
    modal.confirm({
      title: '清理「' + connection?.name + '」的' + scope + '？',
      content: '范围包括此连接的全部资源。删除后无法撤销。当前编辑、确认期间新增的记录和更新过的草稿都会保留。',
      okText: '确认清理', okButtonProps: { danger: true }, cancelText: '取消', onOk: () => save({ ...config, cleanup })
    })
  }
  return (
    <>
      <Button
        type="text" size="small" className="query-storage-button"
        title={readError || status.message + ' · 管理此连接的查询隐私'}
        aria-label="查询保存设置"
        icon={warning ? <WarningOutlined /> : preferences.persistDrafts ? <SaveOutlined /> : <LockOutlined />}
        onClick={() => { setConfig(preferences); setOpen(true) }}
      >
        <Typography.Text type={warning ? 'warning' : 'secondary'} ellipsis>
          {readError ? '本地读取失败' : status.message}
        </Typography.Text>
      </Button>
      <Modal title="查询保存设置" open={open} okText="保存设置" cancelText="取消"
        confirmLoading={saving} onCancel={() => { if (!saving) setOpen(false) }} onOk={confirm}
        okButtonProps={{ disabled: !!readError }} width={480}>
        <Space direction="vertical" size={16} style={{ width: '100%' }}>
          <Typography.Text type="secondary">仅应用于连接「{connection?.name}」下的全部资源</Typography.Text>
          {readError && <Alert type="warning" showIcon message={readError} />}
          <div>
            <Space>
              <Switch aria-label="重启后恢复草稿" checked={config.persistDrafts}
                onChange={checked => setConfig({ ...config, persistDrafts: checked, removeDrafts: false })} />
              <Typography.Text strong>重启后恢复草稿</Typography.Text>
            </Space>
            <div className="query-storage-hint">开启后会恢复本地草稿并保存当前编辑。同一表单以本次编辑为准。关闭后仅在本次会话保留新草稿，可选择清理原有草稿。</div>
          </div>
          <div>
            <Typography.Text strong>执行历史</Typography.Text>
            <Radio.Group className="query-storage-modes" value={config.history}
              onChange={e => setConfig({ ...config, history: e.target.value })}>
              <Radio value="off">不记录</Radio>
              <Radio value="summary">仅摘要</Radio>
              <Radio value="full">摘要和正文</Radio>
            </Radio.Group>
            <div className="query-storage-hint">摘要包含目标、时间、状态和命中统计。只有保存了正文的记录可以打开。</div>
          </div>
          {(config.persistDrafts || config.history === 'full') &&
            <Alert type="warning" showIcon message="查询文本将保存在本机，可能含业务数据。已知凭据会被排除，无法识别所有敏感内容。" />}
          <Space direction="vertical" size={4}>
            {!config.persistDrafts && <Checkbox checked={!!config.removeDrafts}
              onChange={e => setConfig({ ...config, removeDrafts: e.target.checked })}>同时清理此连接已保存的本地草稿</Checkbox>}
            <Checkbox checked={!!config.removeHistory}
              onChange={e => setConfig({ ...config, removeHistory: e.target.checked })}>清理此连接的全部历史记录</Checkbox>
          </Space>
        </Space>
      </Modal>
    </>
  )
})

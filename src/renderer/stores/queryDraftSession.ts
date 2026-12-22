import type { ApiResponse, QueryDraftBatch, QueryDraftContext, QueryDraftSaveResult, QueryEditorState } from '@shared/ipc'
import { QUERY_DRAFT_MAX_BYTES, QUERY_DRAFT_MAX_ENTRIES } from '@shared/ipc'

export function draftKey(ctx: QueryDraftContext): string {
  return JSON.stringify([ctx.connectionId, ctx.resourceName, ctx.queryLanguage, ctx.kind])
}

interface SessionGroup {
  editors: QueryEditorState[]
  bytes: number
  /** Once loaded, absence from this group can mean the user closed a tab. */
  sawDisk: boolean
  state: 'modified' | 'saved' | 'omitted' | 'failed'
}

type SaveDrafts = (data: QueryDraftBatch) => Promise<ApiResponse<QueryDraftSaveResult>>

/** A switch or remount can occur before disk IPC completes. Keep the latest
 * editor group synchronously in this window, even for session-only drafts. */
export class DraftSession {
  private entries = new Map<string, SessionGroup>()

  get(ctx: QueryDraftContext): QueryEditorState[] | undefined {
    return this.entries.get(draftKey(ctx))?.editors
  }

  resume(ctx: QueryDraftContext, disk: QueryEditorState[]) {
    const local = this.entries.get(draftKey(ctx))
    if (!local) return { editors: disk, state: undefined, sawDisk: false }
    // Only merge when this session started with persistence disabled.
    // Never resurrect tabs explicitly closed after reading the saved group.
    const unseen = ctx.kind === 'dsl' && !local.sawDisk
      ? disk.filter(row => !local.editors.some(editor => row.id === editor.id))
      : []
    return {
      editors: [...unseen.map(row => ({ ...row, active: false })), ...local.editors],
      state: local.state, sawDisk: local.sawDisk
    }
  }

  remember(ctx: QueryDraftContext, editors: QueryEditorState[], serialized = JSON.stringify(editors), sawDisk = false): boolean {
    const key = draftKey(ctx)
    const previous = this.entries.get(key)
    this.entries.delete(key)
    const bytes = new TextEncoder().encode(serialized).length
    if (bytes > QUERY_DRAFT_MAX_BYTES || editors.length > QUERY_DRAFT_MAX_ENTRIES) return false
    this.entries.set(key, { editors, bytes, sawDisk: sawDisk || !!previous?.sawDisk, state: 'modified' })
    let total = 0
    let count = 0
    for (const [id, row] of [...this.entries].reverse()) {
      total += row.bytes
      count += row.editors.length
      if (total > QUERY_DRAFT_MAX_BYTES || count > QUERY_DRAFT_MAX_ENTRIES) this.entries.delete(id)
    }
    return true
  }

  /** A late IPC completion may outlive its React panel. The outcome belongs
   * to this revision of the session, never to edits made after dispatch. */
  async save(batch: QueryDraftBatch, save: SaveDrafts): ReturnType<SaveDrafts> {
    const row = this.entries.get(draftKey(batch))
    try {
      const result = await save(batch)
      if (row && row.editors === batch.editors) {
        row.state = !result.success || !result.data ? 'failed' : result.data.omitted ? 'omitted' : 'saved'
      }
      return result
    } catch (error) {
      if (row && row.editors === batch.editors) row.state = 'failed'
      throw error
    }
  }
}

export const draftSession = new DraftSession()

/** One pending write per mounted editor group. The batch always includes all
 * tabs, including inactive ones, and replaces the preceding batch on disk. */
export class DraftWriter {
  private timer?: ReturnType<typeof setTimeout>
  private pending?: QueryDraftBatch
  private revision = 0

  constructor(
    private readonly save: SaveDrafts,
    private readonly report: (message: string, warning: boolean) => void
  ) {}

  schedule(batch: QueryDraftBatch): void {
    this.cancel()
    this.pending = batch
    this.report('待保存', false)
    this.timer = setTimeout(() => { void this.flush() }, 500)
  }

  cancel(): void {
    this.revision++
    clearTimeout(this.timer)
    this.pending = undefined
  }

  async flush(): Promise<void> {
    const batch = this.pending
    if (!batch) return
    const version = this.revision
    clearTimeout(this.timer)
    this.pending = undefined
    try {
      const result = await this.save(batch)
      if (version !== this.revision) return
      if (!result.success || !result.data) {
        this.report(result.error?.message ?? '草稿未保存，请检查磁盘权限', true)
      } else if (result.data.omitted) {
        this.report('敏感草稿仅本次会话可用', true)
      } else if (result.data.evicted) {
        this.report('已保存，早期草稿已按容量清理', true)
      } else {
        this.report('草稿已保存', false)
      }
    } catch {
      if (version === this.revision) this.report('本地保存失败，仅在本次会话保留', true)
    }
  }
}

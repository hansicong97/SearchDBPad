import { computed, ref, shallowRef } from 'vue'
import { invoke } from '@tauri-apps/api/core'

export const engines = {
  elasticsearch: 'Elasticsearch',
  opensearch: 'OpenSearch',
  solr: 'Solr',
}
type Engine = keyof typeof engines
interface Connected {
  engineType: Engine
  version: string
  connectionId: string
  resourceKind: 'core' | 'collection' | 'index'
  capabilities: { documentQuery: boolean }
}
interface Schema {
  fields: { name: string, type: string }[]
  uniqueKey?: string
}
export interface Result {
  total: number
  totalRelation: 'eq' | 'gte'
  took: number
  hits: { id?: string, fields: Record<string, unknown>, sortValues?: unknown[] }[]
}
type Request = { connectionId: string, resourceName: string, requestSeq: number }

async function call<T>(command: string, args: Record<string, string>): Promise<T> {
  const reply = await invoke<{version: number, kind: string, payload: T}>(command, args)
  if (reply.version !== 1) throw new Error()
  return reply.payload
}

function errorText(reason: unknown): string {
  const error = reason as {kind?: string, payload?: {message?: string}}
  return error?.kind === 'error' && error.payload?.message
    ? error.payload.message : '无法读取本地命令响应，请重新连接'
}

export function useSession() {
  const engine = ref<Engine>('elasticsearch')
  const url = ref('http://127.0.0.1:9200')
  const username = ref('')
  const password = ref('')
  const basic = ref(false)
  const connecting = ref(false)
  const connected = ref<Connected>()
  const connectionError = ref('')
  const listing = ref(false)
  const resources = shallowRef<string[]>([])
  const resourceError = ref('')
  const target = ref('')
  const schema = shallowRef<Schema>()
  const schemaError = ref('')
  const selectedEngine = computed(() => connected.value?.engineType ?? engine.value)
  const solr = computed(() => selectedEngine.value === 'solr')
  const resourceKind = computed(() => {
    if (!solr.value) return '索引'
    return connected.value ? connected.value.resourceKind === 'core' ? 'Core' : 'Collection' : 'Collection / Core'
  })

  const source = ref({
    solr: '{\n  "q": "*:*",\n  "fq": [],\n  "rows": 20\n}',
    elastic: '{\n  "query": {\n    "match_all": {}\n  },\n  "size": 20\n}',
  })
  const editor = computed({
    get: () => solr.value ? source.value.solr : source.value.elastic,
    set: (value: string) => {
      source.value[solr.value ? 'solr' : 'elastic'] = value
      invalidate()
    },
  })
  const result = shallowRef<Result>()
  const elapsed = ref(0)
  const queryError = ref('')
  const state = ref<'running'|'success'|'cancelled'|'error'|'idle'>('idle')
  const pending = shallowRef<Request>()
  const canRun = computed(() => connected.value?.capabilities.documentQuery
    && target.value && !pending.value && !connecting.value)
  let active: Request | undefined
  let sequence = 0
  let schemaGeneration = 0
  let listGeneration = 0

  async function abort(payload: Request) {
    const message = JSON.stringify({ version: 1, kind: 'cancel', payload })
    // A synchronous stop can overtake the asynchronous command's registration.
    for (const delay of [0, 8, 32, 100]) {
      if (delay) await new Promise(resolve => setTimeout(resolve, delay))
      if (pending.value !== payload) return
      const reply = await call<{cancelled: boolean}>('cancel', {message})
      if (reply.cancelled) return
    }
    if (active === payload) queryError.value = '未确认停止，请重试'
  }

  function invalidate() {
    const previous = active
    active = undefined
    if (previous) void abort(previous).catch(() => {})
    result.value = undefined
    queryError.value = ''
    state.value = 'idle'
  }

  async function connect() {
    if (connecting.value) return
    connecting.value = true
    connected.value = undefined
    connectionError.value = ''
    clearResource()
    resources.value = []
    resourceError.value = ''
    listGeneration++
    listing.value = false
    const input = JSON.stringify({
      connectionId: crypto.randomUUID(),
      engineType: engine.value, url: url.value.trim(),
      ...(basic.value ? {username: username.value, password: password.value} : {}),
    })
    password.value = ''
    try {
      connected.value = await call<Connected>('connect', {input})
      void refresh()
    } catch (error) {
      connectionError.value = errorText(error)
    } finally {
      connecting.value = false
    }
  }

  async function refresh() {
    if (!connected.value) return
    const generation = ++listGeneration
    listing.value = true
    resourceError.value = ''
    try {
      const data = await call<{resources: string[]}>('resources', {connectionId: connected.value.connectionId})
      if (generation === listGeneration) {
        resources.value = data.resources
        if (target.value && !resources.value.includes(target.value)) clearResource()
      }
    } catch (error) {
      if (generation === listGeneration) resourceError.value = errorText(error)
    } finally {
      if (generation === listGeneration) listing.value = false
    }
  }

  function clearResource() {
    invalidate()
    schemaGeneration++
    target.value = ''
    schema.value = undefined
    schemaError.value = ''
  }

  async function select(resource: string) {
    if (!connected.value) return
    if (target.value !== resource) clearResource()
    const generation = ++schemaGeneration
    target.value = resource
    schemaError.value = ''
    try {
      const data = await call<Schema>('schema', {connectionId: connected.value.connectionId, resource})
      if (generation === schemaGeneration) schema.value = data
    } catch (error) {
      if (generation === schemaGeneration) {
        schema.value = undefined
        schemaError.value = errorText(error)
      }
    }
  }

  async function run() {
    if (!canRun.value || !connected.value) return
    invalidate()
    const payload = {
      connectionId: connected.value.connectionId, resourceName: target.value,
      requestSeq: ++sequence,
    }
    const queryLanguage = solr.value ? 'solr' : 'elasticsearch-dsl'
    const header = JSON.stringify({...payload, queryLanguage}).slice(0, -1)
    // Keep the original text for duplicate-key and numeric checks in the Rust decoder.
    // Syntax must still parse as a single object before embedding it in the envelope.
    try {
      const parsed: unknown = JSON.parse(editor.value)
      if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) throw new Error()
    } catch {
      queryError.value = '查询必须是一个完整的 JSON 对象，请检查引号和括号'
      state.value = 'error'
      return
    }
    const message = '{"version":1,"kind":"query","payload":' + header + ',"query":' + editor.value + '}}'
    active = payload
    pending.value = payload
    state.value = 'running'
    const start = performance.now()
    try {
      const reply = await call<Result & Request>('query', {message})
      if (active !== payload) return
      if (reply.requestSeq !== payload.requestSeq || reply.connectionId !== payload.connectionId ||
          reply.resourceName !== payload.resourceName) throw new Error()
      result.value = reply
      elapsed.value = Math.round(performance.now() - start)
      state.value = 'success'
    } catch (error) {
      if (active !== payload) return
      if ((error as {payload?: {code?: string}})?.payload?.code === 'cancelled') {
        state.value = 'cancelled'
      } else {
        queryError.value = errorText(error)
        state.value = 'error'
      }
    } finally {
      if (active === payload) active = undefined
      if (pending.value === payload) pending.value = undefined
    }
  }

  async function stop() {
    const current = active
    if (!current) return
    try {
      await abort(current)
    } catch {
      if (active === current) queryError.value = '停止请求未送达，请重试'
    }
  }

  return {engine, url, username, password, basic, connecting, connected, connectionError,
    listing, resources, resourceError, target, schema, schemaError, selectedEngine, solr, resourceKind,
    editor, result, elapsed, queryError, state, canRun, connect, refresh, select, run, stop}
}

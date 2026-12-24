// Structural types for the frozen V1 samples. No client runtime dependencies.
export type SearchEngineType = 'elasticsearch' | 'opensearch' | 'solr'
export type SearchAuthType = 'none' | 'basic'
export type SearchQueryLanguage = 'elasticsearch-dsl' | 'solr'
export interface SearchEngineCapabilities {
  resourceCatalog: boolean
  documentQuery: boolean
  documentWrite: boolean
  schema: boolean
  indexManagement: boolean
  bulkTransfer: boolean
  tasks: boolean

  /** Detail flags used by the current Elasticsearch UI. Keeping these
   *  explicit lets a future engine expose only the controls it supports. */
  indices: boolean
  mappings: boolean
  settings: boolean
  aliases: boolean
  indexTemplates: boolean
  dslQuery: boolean
  simpleQuery: boolean
  importExport: boolean
  openCloseIndex: boolean
  shardManagement: boolean
  maintenance: boolean
  deepPagination: boolean
  reindex: boolean
  queryMutation: boolean

  /** Adapter-specific feature flags derived from the detected server version. */
  versionFeatures?: Record<string, boolean>
}
export interface SearchConnection {
  id: string
  name: string
  engineType: SearchEngineType
  url: string
  authType: SearchAuthType
  /** Folder id this connection belongs to. `null` / `undefined` means
   *  the system "未分组" bucket — folders with no `folderId` land there
   *  for backward compatibility with phase 2 entries. */
  folderId?: string | null
  createdAt: string
  updatedAt: string
}
export interface SearchDocumentHit {
  id?: string
  fields: Record<string, unknown>
  sortValues?: unknown[]
  raw?: unknown
}
export interface SearchQueryResult {
  connectionId: string
  resourceName: string
  requestSeq?: number
  took: number
  total: number
  totalRelation: 'eq' | 'gte'
  hits: SearchDocumentHit[]
  raw?: unknown
}
export interface SearchQueryInput {
  resourceName: string
  queryLanguage: SearchQueryLanguage
  query: Record<string, unknown>
  requestSeq?: number
}
export interface SearchEngineCapabilitiesResult {
  connectionId: string
  engineType: SearchEngineType
  capabilities: SearchEngineCapabilities
}
export interface RequestCancelRequest { connectionId: string; resourceName?: string; requestSeq: number }
export interface PublicSearchError {
  code: string
  operation: string
  message: string
}
export type SearchQueryRequest = SearchQueryInput & { connectionId: string }
const PUBLIC_ERROR_MESSAGES: Record<string, string> = {
  cancelled: '请求已取消',
  invalid_request: '请求参数无效，请检查输入',
  auth_failed: '认证失败，请检查用户名和密码',
  timeout: '请求超时，请稍后重试',
  network_error: '无法连接搜索引擎，请检查地址和网络',
  unsupported_capability: '当前引擎或服务器版本不支持此操作',
  parse_error: '请求或服务器响应格式无效，请检查查询与字段格式',
  resource_not_found: '请求的资源或文档不存在，请刷新后重试',
  connection_not_found: '未找到连接，请重新选择连接',
  conflict: '数据版本冲突，请刷新后重试',
  payload_too_large: '请求数据过大，请减小批次或文档大小',
  rate_limited: '服务器请求过于频繁，请稍后重试',
  http_error: '服务器请求失败，请检查请求和服务器状态',
  operation_failed: '操作失败，请检查请求和服务器状态后重试'
}

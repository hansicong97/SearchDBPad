// Compile-time bridge only. Runtime decoding remains a native responsibility.
import type {
  RequestCancelRequest,
  SearchEngineCapabilitiesResult,
  SearchQueryRequest
} from '../../../src/shared/ipc'
import type {
  SearchConnection,
  SearchDocumentHit,
  SearchQueryResult
} from '../../../src/shared/searchEngine'
import type { PublicSearchError } from '../../../src/main/search/errors'

type Envelope<K extends string, P> = { version: 1, kind: K, payload: P }

export type ErrorCode =
  | 'unsupported_capability' | 'http_error' | 'network_error' | 'timeout'
  | 'parse_error' | 'auth_failed' | 'cancelled' | 'invalid_request'
  | 'resource_not_found' | 'connection_not_found' | 'conflict'
  | 'payload_too_large' | 'rate_limited' | 'operation_failed'

type Operation = 'connection' | 'capabilities' | 'resources.query'
  | 'requests.cancel' | 'job' | 'wire.decode'

// Local recording policy and form snapshots are not part of an adapter call.
type Query = Envelope<'query', Required<Omit<SearchQueryRequest, 'history'>>>
type Cancel = Envelope<'cancel', RequestCancelRequest>
type CapabilitiesRequest = Envelope<'capabilitiesRequest', { connectionId: string }>
type Capabilities = Envelope<'capabilities', SearchEngineCapabilitiesResult>
type QueryResult = Envelope<'queryResult',
  Required<Omit<SearchQueryResult, 'hits' | 'raw'>> & {
    hits: Array<Omit<SearchDocumentHit, 'raw'>>
  }
>
type CancelResult = Envelope<'cancelResult', { cancelled: boolean }>
type Failure<C extends ErrorCode = ErrorCode> = Envelope<'error',
  PublicSearchError & { code: C, operation: Operation }
>

export type ClientRequestV1 = Query | Cancel | CapabilitiesRequest
export type ResponseV1 = Capabilities | QueryResult | CancelResult | Failure

// Native storage projection only. The frontend cannot select a credential slot.
type Metadata = Required<Pick<SearchConnection,
  'id' | 'name' | 'url' | 'folderId' | 'createdAt' | 'updatedAt'
>>
type CredentialRef = { kind: 'basic', connectionId: string }
export type ConnectionV1 = Envelope<'connection',
  Metadata & Pick<SearchConnection, 'engineType' | 'authType'> & (
    | { authType: 'none', credentialRef: null }
    | { authType: 'basic', credentialRef: CredentialRef }
  )
>

export type Samples = {
  legacy: Metadata & { authType: 'none' }
  esConnection: ConnectionV1
  osConnection: ConnectionV1
  solrConnection: ConnectionV1
  capabilitiesRequest: CapabilitiesRequest
  capabilities: Capabilities
  esQuery: Query
  osQuery: Query
  solrQuery: Query
  esResult: QueryResult
  osResult: QueryResult
  solrResult: QueryResult
  cancel: Cancel
  cancelResult: CancelResult
  errors: { [C in ErrorCode]: Failure<C> }
}

import type { ApiResponse, RequestCancelRequest, SearchQueryRequest } from '../../shared/ipc'
import type { SearchQueryResult } from '../../shared/searchEngine'
import { cancelRequest, runRequest } from '../search/requestRegistry'
import { getCurrentRequestSignal } from '../search/requestContext'
import { queryResource, safeFailure } from './resource.service'
import { assertObject, assertResourceName } from './requestValidation'
import { beginQueryHistory, cancelQueryHistory, finishQueryHistory } from './queryWorkbench.service'

/** Attach history to the actual registered request. A replaced request and its
 * successor can share the same key, but they never share an AbortSignal. */
export async function handleResourceQuery(
  senderId: number,
  request: SearchQueryRequest
): Promise<ApiResponse<SearchQueryResult>> {
  try {
    assertObject(request)
    assertResourceName(request.resourceName)
    assertObject(request.query)
    if (request.queryLanguage !== 'solr' && request.queryLanguage !== 'elasticsearch-dsl') throw new TypeError()
    const { connectionId, resourceName, queryLanguage, query, history } = request
    const requestSeq = request.requestSeq === undefined ? 0 : request.requestSeq
    return await runRequest(senderId, { connectionId, resourceName, requestSeq }, async () => {
      const signal = getCurrentRequestSignal()
      const id = history?.record === true ? beginQueryHistory({
        connectionId, resourceName, queryLanguage, query,
        source: history.source, title: history.title, form: history.form, dsl: history.dsl
      }) : null
      const onAbort = (): void => cancelQueryHistory(id)
      signal?.addEventListener('abort', onAbort, { once: true })
      try {
        const result = await queryResource(request)
        if (signal?.aborted) throw Object.assign(new Error(), { name: 'AbortError' })
        finishQueryHistory(id, result)
        return result
      } catch (error) {
        const result = safeFailure(signal?.aborted ? Object.assign(new Error(), { name: 'AbortError' }) : error, 'resources.query')
        finishQueryHistory(id, result)
        return result
      } finally {
        signal?.removeEventListener('abort', onAbort)
      }
    })
  } catch (error) {
    return safeFailure(error, 'resources.query')
  }
}

export function handleRequestCancel(
  senderId: number,
  request: RequestCancelRequest
): ApiResponse<{ cancelled: boolean }> {
  try {
    return { success: true, data: { cancelled: cancelRequest(senderId, request) } }
  } catch (error) {
    return safeFailure(error, 'requests.cancel')
  }
}

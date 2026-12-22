import { SIMPLE_QUERY_OPERATORS, type QueryDraftForm } from '../../shared/ipc'

// Only known credential shapes can be detected. Free text may contain arbitrary
// business data, which is why both forms of body persistence require opt-in.
const KEY = /(?:^|[^a-z0-9])(?:pass(?:word|phrase|wd)?|api[-_ ]?key|authorization|(?:access[-_ ]?|refresh[-_ ]?|id[-_ ]?)?token|(?:client[-_ ]?)?secret|credentials?|private[-_ ]?key|access[-_ ]?key)(?:$|[^a-z0-9])/i
const VALUE = /(?:[a-z][a-z0-9+.-]*:\/\/[^\s/]+@|\b(?:bearer|basic)\s+[a-z0-9+/_.=-]+|-----BEGIN [^-\r\n]*PRIVATE KEY-----)/i

export function containsCredential(text: string): boolean {
  // Also handle escaped property names and unfinished JSON while typing.
  const decoded = text.replace(/\\u([a-f0-9]{4})/gi, (_, hex: string) => String.fromCharCode(parseInt(hex, 16)))
  return KEY.test(decoded) || VALUE.test(decoded.replace(/\\\//g, '/'))
}

export function isSensitive(value: unknown, depth = 0): boolean {
  if (depth > 40) return true
  if (typeof value === 'string') return containsCredential(value)
  if (value === null || typeof value !== 'object') return false
  return Object.entries(value).some(([key, child]) => containsCredential(key) || isSensitive(child, depth + 1))
}

/** Copy only known form keys, including during migration. Never persist other
 * renderer-provided properties alongside an otherwise valid snapshot. */
export function readEditorForm(value: unknown, solr: boolean): QueryDraftForm | undefined {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined
  const raw = value as Record<string, unknown>
  const valid = (s: unknown, max = 65536): s is string =>
    typeof s === 'string' && s.length <= max && !/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]/.test(s)
  if (!solr) {
    const { field, operator, value: input } = raw
    const known = SIMPLE_QUERY_OPERATORS.find(name => name === operator)
    if (!valid(field, 1024) || !known || !valid(input)) return undefined
    return { field, operator: known, value: input }
  }
  const { q, fq, sort, start, rows } = raw
  if (!valid(q) || !valid(sort, 16384) || !valid(start, 32) || !valid(rows, 32) ||
      !Array.isArray(fq) || fq.length > 100 || !fq.every(item => valid(item, 16384))) return undefined
  return { q, fq: [...fq], sort, start, rows }
}

export function jsonBytes(value: unknown): number {
  try { return Buffer.byteLength(JSON.stringify(value), 'utf8') }
  catch { return Number.POSITIVE_INFINITY }
}

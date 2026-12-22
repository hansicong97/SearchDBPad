// Run from this checkout with the project's existing TypeScript installation.
// The virtual file keeps JSON literal types and enables excess-property checks.
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import ts from 'typescript'

function check(condition, reason) {
  if (!condition) throw new Error(reason)
}

const samples = JSON.parse(readFileSync(new URL('./v1/samples.json', import.meta.url), 'utf8'))
const virtual = fileURLToPath(new URL('./v1/samples.check.ts', import.meta.url))
const source = [
  "import type { Samples } from './contract'",
  'const samples = ' + JSON.stringify(samples, null, 2) + ' satisfies Samples',
  // An unused @ts-expect-error indicates that a boundary has widened.
  '// @ts-expect-error unknown protocol version',
  'const badVersion: Samples["esQuery"] = { ...samples.esQuery, version: 2 }',
  '// @ts-expect-error history metadata cannot cross the native query boundary',
  'const localHistory: Samples["esQuery"]["payload"] = { ...samples.esQuery.payload, history: { record: true, source: "dsl" } }',
  '// @ts-expect-error credentials must stay outside metadata',
  'const secret: Samples["osConnection"]["payload"] = { ...samples.osConnection.payload, password: "" }',
  '// @ts-expect-error renderer cannot supply a credential slot',
  'const slot: Samples["esQuery"]["payload"] = { ...samples.esQuery.payload, credentialRef: null }',
  '// @ts-expect-error public errors never include a transport body',
  'const body: Samples["errors"]["timeout"]["payload"] = { ...samples.errors.timeout.payload, detail: {} }',
  '// @ts-expect-error results omit engine-native raw values',
  'const raw: Samples["esResult"]["payload"] = { ...samples.esResult.payload, raw: {} }'
].join('\n')

const options = {
  strict: true,
  noEmit: true,
  skipLibCheck: true,
  target: ts.ScriptTarget.ES2020,
  module: ts.ModuleKind.CommonJS,
  types: ['node']
}
const host = ts.createCompilerHost(options)
const original = host.getSourceFile.bind(host)
host.getSourceFile = (name, ...args) => resolve(name) === virtual
  ? ts.createSourceFile(name, source, options.target, true)
  : original(name, ...args)
const program = ts.createProgram([virtual], options, host)
check(program.getSourceFile(virtual), 'TypeScript did not load the sample check')
const diagnostics = ts.getPreEmitDiagnostics(program)
for (const { file, start, code } of diagnostics) {
  const line = file && start !== undefined ? file.getLineAndCharacterOfPosition(start).line + 1 : 0
  // Never include offending fixture values in diagnostic output.
  console.error(`TS${code} in ${file?.fileName ?? 'configuration'} at line ${line}`)
}
check(!diagnostics.length, 'V1 samples must satisfy the shared TypeScript contracts')

// Compare the actual public error catalog without importing runtime services.
const errorsPath = fileURLToPath(new URL('../../src/main/search/errors.ts', import.meta.url))
const errors = program.getSourceFile(errorsPath)
const catalog = errors?.statements.filter(ts.isVariableStatement)
  .flatMap(statement => [...statement.declarationList.declarations])
  .find(declaration => declaration.name.getText(errors) === 'PUBLIC_ERROR_MESSAGES')?.initializer
check(catalog && ts.isObjectLiteralExpression(catalog), 'Missing public error catalog')
check(catalog.properties.length === Object.keys(samples.errors).length, 'Error code count differs')
for (const entry of catalog.properties) {
  check(ts.isPropertyAssignment(entry) && ts.isStringLiteral(entry.initializer), 'Unexpected error entry')
  const code = entry.name.text
  const error = samples.errors[code]?.payload
  check(error?.code === code && error.message === entry.initializer.text, 'Public error mismatch')
}

for (const [prefix, engine] of [['es', 'elasticsearch'], ['os', 'opensearch'], ['solr', 'solr']]) {
  const connection = samples[prefix + 'Connection'].payload
  const request = samples[prefix + 'Query'].payload
  const result = samples[prefix + 'Result'].payload
  check(connection.engineType === engine && connection.id === request.connectionId, 'Wrong target')
  check(request.queryLanguage === (engine === 'solr' ? 'solr' : 'elasticsearch-dsl'), 'Language mismatch')
  if (connection.authType === 'basic') {
    check(connection.credentialRef.connectionId === connection.id, 'Cross-connection credential reference')
  }
  for (const field of ['connectionId', 'resourceName', 'requestSeq']) {
    check(request[field] === result[field], 'Stale query result')
  }
  for (const count of [request.requestSeq, result.took, result.total]) {
    check(Number.isSafeInteger(count) && count >= 0, 'Invalid count or request sequence')
  }
}
for (const [key, value] of Object.entries(samples.legacy)) {
  check(samples.esConnection.payload[key] === value, 'Legacy connection data changed')
}
check(samples.capabilitiesRequest.payload.connectionId === samples.capabilities.payload.connectionId &&
  samples.capabilities.payload.connectionId === samples.solrConnection.payload.id &&
  samples.capabilities.payload.engineType === 'solr', 'Capability target mismatch')
for (const field of ['connectionId', 'resourceName', 'requestSeq']) {
  check(samples.cancel.payload[field] === samples.esQuery.payload[field], 'Wrong cancellation target')
}
const flags = Object.keys(samples.capabilities.payload.capabilities).length
console.log(`V1 passed with TypeScript ${ts.version}, 3 engines, ${flags} flags, ${catalog.properties.length} error codes`)

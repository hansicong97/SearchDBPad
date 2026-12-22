# Windows workbench checks

Run these opt-in checks from the repository root in PowerShell 7 on a Windows x64 desktop with Node.js 20+, npm 10+ and the local Electron runtime. The application and the tests run with the compiled production preload and renderer. Windows are placed off screen and GPU acceleration is disabled. No credentials, existing profile or preconfigured live endpoint are required.

```powershell
npm ci
npm run build
.\tests\live\run-fixtures.ps1
```

## Local engine installations

Provide the root of an extracted Elasticsearch distribution. The directory name must start with `elasticsearch-6.x.y` or `elasticsearch-8.x.y`. The script checks the version returned by the node. For ES 6 use a recent Java 8 JDK supporting `-XX:ActiveProcessorCount`. For ES 8 use its bundled JDK. Change only these example installation paths and the ports as needed.

```powershell
$es = 'D:\softwarePV\elasticsearch'
$jdk8 = 'C:\DevelopmentKit\java\jdk8u345-b01'
$test = '.\tests\live\run-local-es.ps1'
& $test -Distribution "$es\elasticsearch-6.2.4" -Java8Home $jdk8 -Mode ui -Port 19281
& $test -Distribution "$es\elasticsearch-6.3.2" -Java8Home $jdk8 -Mode ui -Port 19282
& $test -Distribution "$es\elasticsearch-6.6.1-tianditu" -Java8Home $jdk8 -Mode ui -Port 19283
& $test -Distribution "$es\elasticsearch-8.6.1" -Mode ui -Port 19284
& $test -Distribution "$es\elasticsearch-8.6.1" -Mode auth -Port 19288
```

Each run creates its own `.orca/live/sdbp-<random-id>/` directory. The launcher copies JVM flags and logging settings, supplies a separate `ES_PATH_CONF`, data directory, logs and temporary directory, and starts a hidden single node listening on IPv4 loopback. Reserve the chosen HTTP port and the transport port 100 higher. The script checks the random cluster name before creating test data. Only its own launcher tree is stopped in `finally`. Existing services, saved connections and original data directories stay untouched.

To verify the [local Windows preview](../../docs/releases/2026-12-22-phase-one-query-workbench.md), add `-PreviewAsar` to the fixture, workbench, UI or auth command. The same Electron driver then loads the packaged main, preload and renderer inside `release/phase1-preview/win-unpacked/resources/app.asar`. Launching the unpacked and portable executables and checking Windows installation remain separate checks.

| Mode | Evidence |
|---|---|
| `probe` | Start, check the isolated node identity and version, then stop. |
| `workbench` (default) | Real Elasticsearch requests through the production IPC bridge. Creates three synthetic order indices, checks discovery, schema, search, error handling, client cancellation, history and draft storage. |
| `ui` | Adds on-screen controls in a real Electron window, target switching, keyboard execution, light/dark themes, stopping, scoped clear, form replay, restart and preservation of a file with a future schema. A loopback proxy delays a response and simulates one 403 for deterministic UI timing. |
| `auth` | ES 8 only. Creates a new [local file-realm user](https://www.elastic.co/docs/reference/elasticsearch/command-line-tools/users-command) in the temporary config using a one-time secret passed over standard input. The isolated node uses [single-node security](https://www.elastic.co/docs/deploy-manage/security/set-up-minimal-security). Confirms real 401 and 403 responses, Basic connection tests, an allowed search and redacted history. HTTP on loopback only, no TLS coverage. |

`run-fixtures.ps1` uses a separate `.orca/live/engines-<random-id>/` profile and synthetic HTTP responses for OpenSearch and Solr. It checks the real window, controls, probe failures, a second launch, legacy replay, opt-in after reload, Solr filters and cleanup confirmation. Record this evidence separately from live server runs.

The console prints the run ID and individual checks. Successful runs produce `passed.json`. Additional evidence may include `restart.json`, `unreadable.json`, `native.json` and PNG captures. Generated profiles, authentication files, raw logs and test indices are local only. Keep these directories out of source control and distributions. Retain only reviewed screenshots and reports when sharing evidence. An interrupted run may leave temporary test data on disk.

## Rust comparison

Build the optional [ES 8 read-only probe](../../native/README.md) once before specifying `-NativeProbe`. It accepts only the loopback test cluster and a fixed request. The test compares the resource names, target mapping, request, hit ID, source, sort values, total and relation. The client and probe have different implementations. The comparison excludes elapsed time.

```powershell
cargo build --manifest-path native/probes/es8-readonly/Cargo.toml --locked
& $test -Distribution "$es\elasticsearch-8.6.1" -Mode ui -Port 19284 -NativeProbe
```

## Electron performance comparison

Use the same root dependencies for both builds. The following prepares an isolated v0.4.1 baseline once without checking out another revision in the working tree. It requires commit `2b3d199` locally and an unused `.orca/bench/v041` destination.

```powershell
$bench = Join-Path (Get-Location) '.orca\bench'
$baseline = Join-Path $bench 'v041'
if (Test-Path -LiteralPath $baseline) { throw 'Baseline already exists' }
New-Item -ItemType Directory -Path $bench -Force | Out-Null
$archive = Join-Path $bench 'v041.zip'
git archive --format=zip --output=$archive 2b3d199
if ($LASTEXITCODE) { throw 'Missing v0.4.1 source' }
Expand-Archive -LiteralPath $archive -DestinationPath $baseline
Push-Location -LiteralPath $baseline
try {
  node ..\..\..\node_modules\typescript\bin\tsc -p tsconfig.main.json
  if ($LASTEXITCODE) { throw 'Baseline compilation failed' }
  node ..\..\..\node_modules\vite\bin\vite.js build
  if ($LASTEXITCODE) { throw 'Baseline renderer build failed' }
} finally {
  Pop-Location
}
& $test -Distribution "$es\elasticsearch-8.6.1" -Mode workbench -Port 19286 -Benchmark
```

For a repeat, run just the last command with both builds prepared. Allow several minutes and avoid competing builds. Five launches per build use fresh profiles and alternate the starting order. The launch interval ends when Monaco accepts focus. The OS disk cache is left in place. On launch five, each build completes three warmups and 30 measured queries, then three warmups and 30 measured cancellations. A readable result requires the hit and the enabled run button. Switching targets cancels both builds under the same conditions. The timer waits for the loading state to end and for the client HTTP connection to close. ES may already have completed the request.

For a focused latency check, append `-LatencyOnly` to `-Benchmark`. This runs just the measurement pair and skips the 60-second idle wait. Exclude these runs from launch and memory comparisons. Both modes record `cancelHttp` for the proxy socket closing, `cancelUi` for the enabled button becoming observable from the main process, and `cancelFrame` for the renderer's own frame interval. The total `cancel` is the slower of the two completion events measured from the main process.

`v041-1.json` through `v041-5.json` and `current-1.json` through `current-5.json` hold measured samples. Report the median, and for queries and cancellations take the 29th sorted observation as P95. Sum the process working sets from `app.getAppMetrics()` after 60 seconds idle. Shared pages may be counted more than once. These numbers describe this Electron comparison only. Clean-machine installation, GPU-on behavior, multi-node clusters, server task cancellation and native application performance need separate verification.

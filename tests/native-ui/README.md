# Windows native preview checks

Use Node 22.22+, PowerShell 7, the [N3 release build](../../native/preview/README.md) in `release/phase2-preview/native/` and WebView2. Run from the repository root. No user connection, profile or credentials are required.

```powershell
node tests/native-ui/fixtures.cjs
$es = 'D:\softwarePV\elasticsearch\elasticsearch-8.6.1'
.\tests\live\run-local-es.ps1 -Mode nativeui -Distribution $es -Port 19294
$env:SDBP_NATIVE_BENCH = '1'
try {
  .\tests\live\run-local-es.ps1 -Mode nativeui -Distribution $es -Port 19294
} finally {
  Remove-Item Env:SDBP_NATIVE_BENCH -ErrorAction SilentlyContinue
}
```

The fixture command uses HTTP responses for OpenSearch 1/2 and Solr 8/9. The two other commands use the [isolated launcher](../live/README.md) with a new test cluster, synthetic orders and a fresh WebView2 profile per launch. The driver attaches to the preview's local WebView2 debug port, uses only synthetic input, checks the main window controls and closes the window. Use an isolated desktop for automation. There is no debug port configured in the shipped application.

The ES window check covers the [sorted ES query](../../native/probes/es8-readonly/case.json), a 24-hour failure filter, field insertion, keyboard run, table/JSON reuse, document expansion, empty results, a proxy 403, loading, Stop and a disconnected HTTP socket. WebView2 device metrics emulate 1366 × 768 and 1920 × 1080 at 100% and 150%. These captures do not test Windows per-monitor DPI switching. The native menu and file dialog checks use [a separate Windows script](../../native/preview/verify-menu.ps1).

The benchmark run performs five process launches with fresh profiles. Launch time includes attaching to WebView2, connecting, selecting the resource and focusing the editable input. The fifth launch warms up each action three times and collects 30 samples. A query ends on a frame containing the hit and an enabled Run button. The proxy holds a real ES response for cancellation. The measurement ends at the later of the client socket closing and the UI becoming ready. ES may have already finished. Working set is collected for the test process and its WebView2 descendants after 60 idle seconds. Shared pages can be counted more than once.

Review `.orca/live/<run>/native-window.json`, `native-fixtures.json` and PNG captures. Only successful runs produce the matching final JSON. Profiles and raw logs stay in the local test directory.

# Windows GPU comparison with the phase two previews

Use PowerShell 7 and Node 22.22+ on a local Windows desktop. Keep both existing production builds and `evidence/orders.json` under `release/phase2-preview/`. These scripts do not build the apps or change existing packages. Run from the repository root.

```powershell
.\tests\gpui\web.ps1 -Distribution 'D:\softwarePV\elasticsearch\elasticsearch-8.6.1' -Port 19321
# Replace the placeholder with the run ID printed after PASS.
node tests/gpui/web-report.cjs sdbp-<32-hex-digits>
```

The optional `-Smoke` switch runs each preview once with shortened warmups, sample counts and idle time. Exclude those results. The report command checks the existing preview hashes and both sample sets before writing `web-summary.json` under `.orca/live/<id>/`. Review the summary, `electron.json`, `tauri.json` and the two `*-5-orders.png` screenshots. Keep profiles, logs, the ES node and the temporary launcher local.

## Scope and controls

- The temporary launcher changes only the `nativeui` entry in a copy of [the existing isolated launcher](../live/run-local-es.ps1). One random single-node cluster supplies both clients. Both the launcher and seed function check its name and ES version. The launcher reserves the HTTP port and port + 100 before startup, uses separate data and configuration, and terminates its own launcher tree.
- Each iteration starts the packaged EXE with a new profile. Electron uses its unpacked EXE, excluding portable extraction. Tauri uses the native EXE and its WebView2 loader. Each has a private loopback debugging port for the duration of the process. Background throttling and occlusion suppression are disabled by test flags. No GPU override is applied. Record CDP `SystemInfo.getInfo`, including the actual ANGLE renderer, compositing status and driver, for every process launch.
- Start order alternates. Keep OS caches, normal monitor DPI and each app's default window geometry. Browser content sizes and device pixel ratios are in the raw reports. The two editors, connection flows and engine capabilities differ.
- Both clients run the default `match_all`, `size: 20` against `sdbp-orders-a` with one matching document. The proxy checks each request and forwards it to ES. The fifth launch runs three warmups then 30 timed iterations for each action. P95 uses nearest rank (5th of 5, 29th of 30). After sampling memory, each client sends the same failed-orders filter, checks all ten IDs in descending order and the exact total of 12, then checks that switching to JSON reused the single search.
- This is an opt-in desktop benchmark. A detached debug connection, OS scheduling, composition and security software may affect timings. Repeat across hosts before extrapolating.

## Reading the evidence

| Field | Definition |
|---|---|
| `attachedMs`, `scriptMs` | Spawn to CDP attachment and start of renderer automation, respectively. The latter waits until the real document is interactive. |
| `firstPaintMs`, `firstContentfulPaintMs` | Chromium Paint Timing events relative to spawn. They exclude OS window chrome. The extra double-RAF `observedFrameMs` is diagnostic only. |
| `editorMs` | First successful focus of a visible, enabled, writable editor element. Tauri supports this offline. Electron mounts Monaco after clicking an isolated saved connection and selecting the target. |
| `connectMs`, `selectMs`, `enabledMs`, `queryableMs` | Automated connect, target selection, enabled Run, then confirmed selected target plus writable editor and enabled Run on a frame. Tauri receives the proxy URL through the connection form. Electron's profile contains only the test connection. |
| `*AfterFcpLowerBoundMs` | Per run, take the later of first contentful paint and automation readiness. DOM focus can precede content actually appearing. These are lower bounds, not capture of the physical screen. |
| `query`, `cancel` | Renderer click to a RAF with the expected hit and enabled Run, or the later of a ready UI and proxy-observed client disconnect. The proxy withholds an already received ES reply. Server-side cancellation is unmeasured. |
| `cancelHttp`, `cancelUi` | Elapsed time since the renderer click. Translate the Node timestamp using the midpoint of the fastest of 12 CDP round trips. The raw offset and RTT are in `clock`. |
| `*Driver` | Include the CDP dispatch and, for UI completion, the return trip. The overall driver cancellation value includes the slower completion event. |
| `usage` | One snapshot after 60 idle seconds, with all live descendants. Working sets include potentially duplicated shared pages. Private bytes are private commit. GPU dedicated/shared bytes come from Windows GPU Process Memory counters, summed across matching PID instances. Null means no corresponding counter. Keep these measures separate. |

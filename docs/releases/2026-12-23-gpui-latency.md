# SearchDBPad · GPUI 第二轮性能与输入验证

2026-12-23，Windows x64，本地只读预览 `0.5.0-preview.4`。沿用[上轮三端对照](2026-12-23-gpui-workbench.md)的订单场景和计时终点。

**建议继续验证 GPUI，保留 Electron 默认入口。** 合并三批结果后，工作集、查询和取消达到候选目标。编辑器可输入中位数仍比 800 ms 多 192 ms。第 1 批取消有两次超过 40 ms，另外两批未复现。正式迁移前还需验证稳定性、真实输入法、不同显卡和凭据隔离。

## 本机试用与证据

- 双击 [Windows x64 EXE](../../release/gpui-latency/searchdbpad-gpui.exe) 或解压 [单文件 ZIP](../../release/gpui-latency/SearchDBPad-GPUI-0.5.0-preview.4-x64.zip)。包未签名，试用步骤见[独立工作区](../../native/gpui-preview/README.md)。未改旧连接、默认安装包、Tauri 和主客户端。未对外发布。
- [离线对照页](../../release/gpui-latency/evidence/index.html)可切换批次、查看每次启动和请求，浏览 19 张截图。需保留同目录的 `data.js` 和 `desktop/`。另有[原始记录](../../release/gpui-latency/evidence/raw/)、[汇总](../../release/gpui-latency/evidence/summary.json)、[检查日志](../../release/gpui-latency/evidence/checks/)及[包回归](../../release/gpui-latency/evidence/package/)。这些本地文件随 `release/` 被 Git 忽略。
- ZIP 19.88 MiB，EXE 48.81 MiB。GPUI 0.3.0、GPUI Kit 1.1.0、V1 核心与 N2 传输层版本沿用上轮。无新增依赖，运行需要 Windows D3D11、DXGI、DirectWrite 和系统 TLS，无 WebView。EXE 与 ZIP 哈希见 [SHA256SUMS.txt](../../release/gpui-latency/SHA256SUMS.txt)。回读 ZIP 校验唯一条目与 EXE 字节一致。
- 计时与实服桌面验收使用同源 release 版加 `probe`，SHA-256 为 `d069fa49aa357d860a3498e185275bc1ae38f96b9b4b28290f0dc8b7dece9657`，保存在 `.orca/gpui-next/recorded/`。试用 EXE 排除探针和标记文本模拟代码，独立使用 Win32 消息验收。探针会记录合成内容，仅限临时回环节点。

## 三批正式结果

同一台 RTX 5070 Laptop GPU 笔记本，系统缩放 125%。各次均报告 NVIDIA 硬件设备，软件模拟为 false。每批启动 5 个新进程，不清 OS 缓存。第 5 个进程热查询、取消分别预热 3 次再测 30 次，最后空闲 60 秒采集完整进程树。第 1 批出现长尾后确定追加两批，无删样。每批使用新的 ES 8.6.1 隔离节点和同样的合成样例。

| 指标 | 上轮 GPUI | 本轮合并 | 目标 | 结果 |
|---|---:|---:|---:|---|
| 可输入中位数 | 1196.31 ms | 991.62 ms | ≤800 ms | 超出 191.62 ms |
| 空闲工作集 | 122.29 MiB | 122.76 MiB | ≤150 MiB | 达到 |
| 查询 P95 | 33.39 ms | 19.41 ms | ≤25 ms | 达到 |
| 取消 P95 | 34.44 ms | 10.98 ms | ≤20 ms | 合并达到，第 1 批超出 |

时间单位为 ms。下表每格为中位数 / P95。合并统计按原始样本重排，P95 取升序第 ⌈0.95 × n⌉ 项。上轮为 5 次启动及各 30 次操作，本轮为 15 次及各 90 次。

| 批次 | 编辑器可输入 | 热查询 | 取消 | HTTP 断开 |
|---|---:|---:|---:|---:|
| 旧探针本轮复测 | 1192.16 / 1426.49 | 24.12 / 29.51 | 15.45 / 34.81 | 0.80 / 1.14 |
| 新版第 1 批 | 1063.50 / 1091.04 | 15.90 / 23.03 | 8.72 / 42.75 | 1.00 / 1.57 |
| 新版第 2 批 | 958.12 / 991.62 | 16.29 / 19.41 | 9.11 / 10.51 | 0.74 / 1.35 |
| 新版第 3 批 | 998.82 / 1034.21 | 15.83 / 18.20 | 8.39 / 10.51 | 0.92 / 2.05 |
| 新版合并 | 991.62 / 1091.04 | 15.95 / 19.41 | 8.72 / 10.98 | 0.89 / 1.56 |

首帧回调 990.94 / 1090.42，编辑器已获焦后再填入回环地址并连接，目标和 Mapping 可查为 1059.35 / 1221.42。外部驱动观察到就绪为 1069.77 / 1236.21。计入指令文件与轮询时查询为 30.84 / 32.31，取消为 19.94 / 22.75。候选门槛使用应用计时。15 次启动均在测试版已运行过的环境下完成，桌面验收首次拉起同一文件的可输入时间为 2042.95 ms。该次另列，不能把约 1 秒推断为干净机首次运行保证。

正式操作全部在活动、可见窗口取样。查询为 `sdbp-orders-a` 的 `match_all`，size 20，命中 1 条。应用从运行或停止开始，等对应结果进入 Render 后注册的下一帧回调。取消取界面恢复与 HTTP 断开的较晚值。未用光学设备测上屏。代理等 ES 已经返回再扣住响应，**确认客户端断开，未测 ES 服务端任务终止**。订单正确性另测。

| 空闲快照 | 进程数 | 工作集 MiB | 私有提交 MiB | 专用显存 MiB | 共享显存 MiB |
|---|---:|---:|---:|---:|---:|
| 第 1 批 | 1 | 122.52 | 113.68 | 42.92 | 1.60 |
| 第 2 批 | 1 | 123.11 | 115.57 | 42.92 | 1.60 |
| 第 3 批 | 1 | 122.76 | 113.47 | 42.92 | 1.60 |

工作集取三次快照中位数。第三批 Node 的 60 秒定时器早返回了 0.235 ms，保留原值。按最后一次取消的较晚时间点与内存采样进程记录的 UTC 时间，三次实际间隔分别为 60466、60476、60463 ms。驱动另加等待下限供复测。显存单列，未加到工作集。

## 改动与归因

同一个探针 EXE、同一节点交替启动三种配置，各 5 次，最后一轮每种操作各 3 次预热和 30 次实测。热操作顺序为串行、最终配置、仅预热。此组用于定位原因，未混入三批正式样本。

| 配置 | 可输入中位数 ms | 查询 P95 ms | 取消 P95 ms |
|---|---:|---:|---:|
| 串行加载字体、立即刷新 | 1252.59 | 33.21 | 33.40 |
| 并行预热字体、立即刷新 | 965.68 | 31.90 | 33.78 |
| 并行预热、合并短请求刷新 | 965.16 | 17.67 | 10.25 |

**启动。** 在 GPUI 初始化图形设备时，用同一文本系统预热 Kit 默认等宽字体、缺失字体回退探测与系统字体。保留完整组件初始化、主题字体选择、编辑器和高亮。15 次启动的各段中位数为进入 main 前 94.65、Windows 平台构造 39.73、应用构造 0.82、进入平台回调 486.15、组件同步初始化 4.07、建窗 358.09、视图构造 0.95、到首帧回调 13.35 ms。字体预热自身 287.65 ms，与图形初始化重叠。各段中位数不能直接相加。

额外在临时 crate 副本插入时间点，一次诊断观测到 D3D11 设备创建约 457 ms，窗口放置和显示调用段约 299 ms，其中可能包含嵌套的系统事件。一次采样不足以确定底层原因或可优化比例。未修改 Cargo 缓存。初期试过单次异步重绘和关闭 DirectComposition 的 D3D11 路径，取消 P95 仍为 35.68、35.04 ms。最终版未采用这两项，保留 `forbid(unsafe_code)`。这些原始文件在 `evidence/diagnostics/`。

**查询与取消。** 立即发出请求、锁定目标并接受 Esc。短请求不主动触发一次清空表格的绘制，32 ms 后仍在运行才安排加载刷新，其他原因引发的重绘也会显示加载状态。任务编号阻止迟到的计时器干扰下一次查询。正文在加载画面出现后锁定，之前若已修改则拒绝展示过期响应。停止时避免重复绘制未变化的加载状态，等待任务结束后恢复运行。N2 取消和 HTTP 行为不变。

为核对慢请求，单独等加载帧出现并确认正文不可编辑，再通过 GPUI 分派 Esc。加载帧 50.91 / 53.62 ms，30 次停止 8.40 / 10.60 ms，HTTP 断开 0.89 / 1.43 ms。这组数据单列。正式 90 次中有 3 次取消超过 20 ms，最长 52.12 ms，另有 1 次查询超过 25 ms。两次最慢取消的状态已在 0.21 和 0.41 ms 写入，但到 Render 又等了 28.38 和 32.15 ms。尚未查明调度波动原因。

## 分层验收与决策

| 层次 | 已实测 | 仍有限制 |
|---|---|---|
| 实服 | 仅测试脚本的新 ES 8.6.1 节点，先核对端口、随机集群名与版本。14 条订单中 12 条匹配，前 10 条 ORD-20716 至 ORD-20707。校验排序、数组、中文嵌套字段、缺失与 null、N1 固定样例和空结果 | 实服 OpenSearch、Solr、远程 TLS、受限账户与服务端任务终止未测 |
| 桌面 | 16 项检查通过，19 张截图。字段插入、表格和 JSON 复用、展开、深浅色、三条分隔线、窄窗、键盘、取消、正文提前改动与旧响应隔离 | 自动化窗口，系统实际 125%。未改系统缩放，未测跨显示器 |
| 中文 | Win32 WM_CHAR 输入“北京订单”。在编辑器标记区模拟拼音、更新、回车保护、确认、撤销与取消。9 个中间步骤没有新搜索，最终 Ctrl+Enter 发出唯一一次 ES 查询，返回北京 5 条 | 模拟使用真实编辑器的 EntityInputHandler，未驱动 Windows 输入法候选窗或物理键盘 |
| 模拟 | 403 恢复。模拟一万行只绘制 [0,9)、[4995,5004)、[9991,10000)，首尾跳转不重发查询。无探针 EXE 通过模拟 ES 8.6.1、OpenSearch 2.14 和 SolrCloud 9.6.1 实窗回归 | 不能据此推断实服万行速度或其他版本兼容性 |
| 工程 | typecheck、343 项 Vitest、生产 build、隔离 pack、V1 契约通过。Rust 核心 11、N2 13、GPUI 6 项通过。三工作区 fmt、check 和严格 Clippy 通过，GPUI 两个 release 构建通过 | Vite 有 CJS 和大包提示，窗口日志有 libpng iCCP 警告。未测干净 Windows 和无 GPU 环境 |

旧版首次复跑在空闲取样后等 N1 结果超时，已保存不完整记录和事件，未纳入统计。随后同哈希旧探针完整通过，超时原因未定位。三批新版均完成空闲后的真实查询。

按[路线图第 4 节](../plans/2026-12-22-search-workbench-upgrade-roadmap.md)，相对上轮 GPU 开启的 Electron，合并启动与工作集改善超过 20%，查询和取消合并 P95 均在容差内。上轮 Electron 为 2747.4 ms、529.56 MiB、46.0 ms、26.7 ms。Tauri 为 1499.9 ms、483.15 MiB、15.6 ms、9.0 ms，其首次内容绘制为 2085.1 ms。网页两端本轮未重测，工作集相加可能重复计入共享页，自动化与呈现边界不同。GPUI 只实现单会话只读子集。建议先在另一台 Windows 设备和真实拼音输入法上复测，再决定是否投入更多客户端能力。

## 复测

在仓库根目录运行 PowerShell 7，使用项目内工具链及 Node 22。见[构建说明](../../native/gpui-preview/README.md)和[隔离要求](../../tests/live/README.md)。计时期间不并发构建。每次启动器退出后只停止本轮测试进程，记录存于 `.orca/live/sdbp-*`。

```powershell
npm run typecheck
npm test
npm run build
npm run pack -- --publish never --config.electronDist=node_modules/electron/dist --config.directories.output=.orca/gpui-next/pack
node native/wire/check.mjs
pwsh -NoProfile -File native/gpui-preview/windows.ps1 -Package
node tests/gpui/package-smoke.cjs
node tests/gpui/package-smoke.cjs --engines
pwsh -NoProfile -File tests/gpui/gp.ps1 -Mode Desktop
foreach ($i in 1..3) { pwsh -NoProfile -File tests/gpui/gp.ps1 -Mode Benchmark }
pwsh -NoProfile -File tests/gpui/gp.ps1 -Mode Loaded
pwsh -NoProfile -File tests/gpui/gp.ps1 -Mode Compare
pwsh -NoProfile -File tests/gpui/gp.ps1 -Mode Benchmark -Executable .orca/gpui/recorded/searchdbpad-gpui-probe.exe
```

需要重建本地对照页时，按以下顺序替换运行编号。要求保留上轮基准目录及匹配的本轮 ZIP、试用版和探针。最后一个旧版复测编号可省略。额外诊断可在设置好 `windows.ps1` 的编译环境后运行 `node tests/gpui/trace-startup.cjs`，将打印目录下的探针作为 Smoke 的 `-Executable`，另查该轮 `gp-1/app.log` 的 TRACE 微秒时间点。

```powershell
node tests/gpui/latency.cjs sdbp-1e58fdcf5e614c8f83922c0ed5b8f2c4 sdbp-c0ffb2e9ad3e40909227a5d2acc69de2 sdbp-5fbe4e8405a54d0a80d855fbc73897d9 sdbp-874e23f7095540faaf227edac91dcc38 sdbp-3c93fe0c706a4120a4d1b885577d4a1b sdbp-cfc99d1f661e449e95cb110d802c90e7 package-7yHZot package-GStLxq sdbp-bced3ac70e364facbc2ab3918a2ca589
& .\node_modules\electron\dist\electron.exe tests/gpui/verify-latency.cjs
```

# SearchDBPad · GPUI 独立工作台实测

2026-12-23，Windows x64，本地原型 `0.5.0-preview.3`。对照为第二阶段 `0.5.0-preview.2` 的两个已有生产包。

**建议保留 Electron 主线，GPUI 只继续做一次有范围的性能与输入验证。** GPUI 在这台电脑上达到可输入的时间最短，空闲工作集比 Electron 少 76.9%，比 Tauri 少 74.7%。四项候选目标中达到内存一项。Tauri 的热查询和取消最快。GPUI 的取消 P95 比 Electron 高约 29%，超过[路线图第 4 节](../plans/2026-12-22-search-workbench-upgrade-roadmap.md)的 10% 容差，现阶段不宜扩大迁移。

## 试用和回查

- [独立工作区](../../native/gpui-preview/README.md)包含连接方式、订单 DSL、构建步骤及限制。使用仓库下 `release/gpui-preview/searchdbpad-gpui.exe` 或解压 `SearchDBPad-GPUI-0.5.0-preview.3-x64.zip`。ZIP 内只有未签名的 x64 EXE。没有安装、发布或打开旧版配置。
- 本机离线页 `release/gpui-preview/evidence/index.html` 可切换 13 项指标、逐次采样和 22 张截图。请保留相对目录。汇总在 `summary.json`，截图和逐条记录在 `web/`、`gpui/` 和 `package/`。日志在 `checks/`。打包与证据目录均由 Git 忽略。
- [核心](../../native/crates/searchdbpad-core/)和 [N2](../../native/transport/README.md) 沿用现有代码。独立工作区锁定官方 [GPUI 0.3.0](https://github.com/zed-industries/gpui)、[GPUI Kit](https://github.com/longbridge/gpui-kit) 的 gpui-component 1.1.0 和图标库。Windows D3D11 着色器由 [shaders.ps1](../../native/gpui-preview/shaders.ps1) 在项目内编译。PE 导入表见 `package/imports.txt`。
- 试用 EXE 的 SHA-256 为 `c8496a5624800699e66331eade61ac3147debb0e64b28265f33a1c51e74af7c5`，ZIP 为 `20653cf90437ed72750d9e1254328b938aae64c85b3329e17d89beb67a4beaad`。ZIP 解压流已与 EXE 核对。重新链接的二进制可能具有不同哈希。
- GPUI 计时与桌面实服使用同源 release 构建，额外启用 `probe`，SHA-256 为 `d2aafd2a72f91a1e2f298c8d11c1265e3731420ca8a8cf66c81f0759a76bff07`。本机留存于 `.orca/gpui/recorded/`。该构建含 JSONL 测试通道与打点，试用 EXE 排除了这部分代码，并用 Win32 消息独立验收。没有把这两份 EXE 视为同一个文件。

## 三端生产构建

Core i9-14900HX，RTX 5070 Laptop GPU，驱动 32.0.16.2147，系统实际缩放 125%。Electron 和 WebView2 各 5 次均由 Chromium SystemInfo 报告 NVIDIA ANGLE D3D11、GPU 合成开启。GPUI 各次窗口的 gpu_specs 均为 NVIDIA 同型号且软件模拟为 false，导入和窗口模块记录可见 D3D11、DXGI。没有关闭 GPU。旧轮关闭 GPU 的 2500 / 1501 ms 和 478.2 / 480.9 MiB 只保留为[历史记录](2026-12-23-phase-two-workbench.md)。

各端保留默认窗口。内容区约为 1266 × 738、1280 × 780 和 1366 × 768 逻辑像素。三端使用相同隔离脚本与相同数据生成规则，Electron 和 Tauri 交替启动并共用一个 ES 节点，GPUI 单独起同版本节点。日期相对各轮的播种时刻生成，订单 ID 和业务字段一致。未清除 OS 缓存，未重启电脑。正式测量与功能验收分开。

### 启动

单位为 ms，每格为中位数 / P95。每端 5 次新进程，P95 是第 5 个排序值。Electron 不计便携包自解压。网页端新建独立配置，GPUI 不读写配置。

| 阶段 | Electron | Tauri + Vue 3 | Rust + GPUI |
|---|---:|---:|---:|
| 首帧代理 | 1966.7 / 2177.0 | 2085.1 / 2128.7 | 1195.7 / 2012.6 |
| 首次内容绘制 | 2419.2 / 2635.4 | 2085.1 / 2128.7 | 同上，首帧即为工作台 |
| 编辑器可聚焦且可写 | 2747.4 / 2993.8 | 1499.9 / 1706.0 | 1196.3 / 2013.3 |
| 每次取可输入和内容绘制的较晚者 | 2747.4 / 2993.8 | 2085.1 / 2128.7 | 1196.3 / 2013.3 |
| 已连接且目标可查 | 2765.1 / 3012.2 | 1756.3 / 2060.5 | 1255.6 / 2137.5 |

- Electron 自动点击临时保存的测试连接后选择目标并聚焦 Monaco。Tauri 可离线聚焦 textarea，再填地址、连接、选择目标。CDP 附着的中位数各为 1030、1338 ms，部分工作与渲染并行，不能直接减去。Tauri 的 DOM 可聚焦与运行按钮可用均早于首次内容绘制，按内容可见下界计，其可查中位数也为 2085.1 ms。
- GPUI 首次 Render 时注册下一帧回调，读取编辑器焦点，程序填写回环地址、连接、选目标并等待 Mapping 后的帧。外部驱动得知就绪为 1268.3 / 2152.6 ms。网页端为 Chromium FP/FCP 与 requestAnimationFrame，三者都未用光学设备测最终上屏。不同编辑器、自动化、窗口面积和功能量限制了横向推断。
- 可输入中位数比 Electron 短 56.5%，比 Tauri 的 DOM 口径短 20.2%，仍高于 800 ms。GPUI 第一轮进入 main 之前用了 911 ms，后四轮为 86–97 ms，原因未确定。各段中位数为进程拉起到 main 94 ms、平台初始化 499 ms、组件初始化 263 ms、进入建窗回调 332 ms、工作台构造 1 ms、到首帧回调 13 ms。各段中位数不可相加替代总耗时中位数。

### 热查询与停止

第 5 次启动执行，在 `sdbp-orders-a` 发 `match_all`、`size:20`，仅 1 条命中。每种操作先预热 3 次，再取 30 次。P95 取排序后第 29 项。数值为 ms，中位数 / P95。14 条订单正确性场景另测，未混入时延样本。

| 指标 | Electron | Tauri + Vue 3 | Rust + GPUI |
|---|---:|---:|---:|
| 热查询到结果可读 | 35.90 / 46.00 | 14.75 / 15.60 | 24.47 / 33.39 |
| 取消到界面恢复且 HTTP 断开 | 14.00 / 26.70 | 5.70 / 9.00 | 14.46 / 34.44 |
| 其中 HTTP 断开 | 2.48 / 3.87 | 2.23 / 4.34 | 0.91 / 1.33 |
| 含外部驱动的查询 | 39.82 / 49.78 | 16.28 / 17.12 | 31.13 / 46.98 |
| 含外部驱动的取消 | 23.34 / 38.06 | 7.25 / 10.53 | 19.96 / 52.50 |

网页驱动从页面按钮点击计到包含预期命中且按钮恢复的动画帧。GPUI 从工作台运行方法开始，等待成功结果所在 Render 注册的下一帧回调。后者可能额外等待刷新。外部计时包括 CDP 或文件轮询。取消取应用界面恢复和代理观测 HTTP 断开的较晚者。跨进程对时方法见脚本，毫秒以下差异需谨慎。代理暂缓已经收到的 ES 响应，**只确认客户端断开，未测服务器任务终止**。

GPUI 的查询 P95 比 Electron 低 27.4%，但未达到 25 ms。取消 P95 超过 20 ms，HTTP 已快于界面恢复。下一轮优先在相同帧边界下复核呈现时序，并拆分平台、组件和 D3D 窗口初始化。现有证据不足以把延迟归因于某一个库或网络。

### 空闲和包体

查询与取消后空闲 60 秒，单次采样，单位均为 MiB。工作集逐进程相加会重复计入共享页，私有提交可能包含非驻留页。GPU Process Memory 计数器按 PID 汇总，显存不加到工作集。内存与显存均未计算分位数。

| 生产构建 | 进程 | 工作集 | 私有提交 | 专用显存 | 共享显存 | 分发 / 解包 | 外部依赖 |
|---|---:|---:|---:|---:|---:|---:|---|
| Electron | 4 | 529.56 | 474.88 | 52.71 | 5.08 | 79.29 / 376.74 | 便携包包含 Electron 32.3.3 |
| Tauri | 7 | 483.15 | 252.52 | 32.55 | 1.44 | 5.44 / 14.13 | ZIP 含加载 DLL，另需 WebView2，实测 159.0.4402.72 |
| GPUI | 1 | 122.29 | 113.93 | 42.92 | 1.60 | 19.87 / 48.78 | ZIP 含单个 EXE，Windows D3D11、DirectWrite、系统 TLS |

按完整工作集，GPUI 达到 150 MiB 目标，私有提交也更低。其专用显存高于 Tauri。三端包体包含的运行时范围不同。

## 分层验收

| 证据 | 实测结果 | 未覆盖 |
|---|---|---|
| 真实 ES 8.6.1 | 三端执行近一天失败订单，14 条中精确命中 12 条，返回 10 条，ID 从 ORD-20716 到 ORD-20707。GPUI 另核对排序、嵌套中文地名、数组、null 与缺失、空结果、N1 固定样例的 ID 1 和排序值 3 | 真实 OpenSearch、Solr、远程 TLS、本轮 GPUI 的 Basic 实服权限 |
| GPU 桌面交互 | GPUI 测试版 14 项通过。Alt+F、Ctrl+Enter、Esc 和 Ctrl+Alt+Home / End 经 GPUI 键盘分派。双视图与展开仅一次搜索。三条分隔线经 Win32 消息实拖，左 232→268.4、右 280→316.4、上下比例 49%→54.27%。深浅主题、字段抽屉和 670 × 470 窄窗均已截图 | 键盘与鼠标为自动化输入。跟随系统未实测切换系统主题。无写入故没有破坏性确认场景 |
| DPI 与中文 | 原生系统 120 DPI，客户区实测含 1920 × 1080、1366 × 768 和 838 × 588 物理像素。WM_CHAR 输入“北京订单”并回读一致 | 未切换系统至 100% / 150%，未跨物理显示器，未实测中文输入法候选词、组词、撤销或选词回车 |
| 模拟服务 + 真实窗口 | 模拟 403、加载、停止、恢复。模拟 10,000 条经 N2 返回，在表头、中间和末尾绘制范围依次为 [0,9)、[4995,5004)、[9991,10000)，键盘首尾跳转通过，滚动未再发请求 | 不代表实服万行查询速度，也未测持续滚动帧率 |
| 试用 EXE | Win32 定向输入地址和点击。模拟 ES 8.6.1、OpenSearch 2.14.0 与 SolrCloud 9.6.1 均通过，核对唯一搜索、行状态、下界、Collection、Schema、GET select、sku 主键前导零与正常退出 | 干净 Windows、安装升级、无可用 GPU 的机器未测 |
| 静态检查与构建 | Node 22.22.0、npm 10.9.4。根项目 typecheck、343 项 Vitest、build、隔离输出 pack 和 V1 检查通过。Rust 核心 11 项、N2 13 项、GPUI 6 项通过。GPUI fmt、release check、Clippy 严格检查及两种构建通过。离线页在 1222 / 671 / 391 px 核对 13 个指标和 22 张图 | Vite 提示 CJS API 弃用与大包，部分窗口记录出现 libpng iCCP 警告，截图解码通过 |

内存减少的同时仍有功能差距。GPUI 提供一个会话的受限只读查询，未移植 Electron 的写入、历史、收藏、列管理、导入导出，也未覆盖 Tauri 文件菜单。没有用删减对照端功能来抵消差异。

## 复测

在根目录使用 PowerShell 7、本机项目工具链和已安装的 Node 22.22.0。保留第二阶段目录。一次只运行一个计时脚本，避免并行构建。见[独立构建说明](../../native/gpui-preview/README.md)、[网页两端驱动说明](../../tests/gpui/web.md)和[隔离节点约束](../../tests/live/README.md)。

```powershell
npm run typecheck
npm test
npm run build
npm run pack -- --publish never --config.electronDist=node_modules/electron/dist --config.directories.output=.orca/gpui/pack-retry
node native/wire/check.mjs
pwsh -NoProfile -File native/gpui-preview/windows.ps1 -Package
node tests/gpui/package-smoke.cjs
node tests/gpui/package-smoke.cjs --engines
pwsh -NoProfile -File tests/gpui/web.ps1 -Port 19321
pwsh -NoProfile -File tests/gpui/gp.ps1 -Mode Smoke
pwsh -NoProfile -File tests/gpui/gp.ps1 -Mode Benchmark
pwsh -NoProfile -File tests/gpui/gp.ps1 -Mode Desktop
```

两个启动器复用 tests/live 的临时节点流程。检查 HTTP 和加 100 的 transport 端口，使用新配置、日志、数据目录和随机集群名，校验身份再写合成数据，finally 只关闭本轮进程树。临时目录保留在 `.orca/live/`，不随包分发。不要把真实连接或密钥用于测试通道。以下为本轮回查示例，重跑时替换为新编号。最后两个目录来自无探针 EXE 的两次回环回归，需与当前试用包哈希相符。

```powershell
node tests/gpui/web-report.cjs sdbp-e759c2d7faf041f8a3c746070e4aded7
node tests/gpui/report.cjs sdbp-e759c2d7faf041f8a3c746070e4aded7 sdbp-b3f8b608a147460696488e5348c99bdc sdbp-f1c1b7fd2a9d4b64b78afa06cc343fbe package-kHo5ws package-K6mKPD
.\node_modules\electron\dist\electron.exe tests/gpui/verify-report.cjs
```

N2 测试在限制回环 TCP 的沙箱中曾超时，允许本机回环后通过。Electron 解包检查在工具下载受限时失败，使用可访问工具的环境重跑通过。第一阶段便携包及第二阶段全部 6 个已有哈希复核一致。

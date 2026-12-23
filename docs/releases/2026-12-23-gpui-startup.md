# SearchDBPad · GPUI 启动与编辑可靠性验证

2026-12-23，Windows x64，`0.5.0-preview.5`。本轮继续验证启动、取消和中文编辑。**保留 Electron 默认入口，GPUI 继续做独立只读工作台。** 常规包已经体现出启动和内存优势。要把本机可输入中位数压到 800 ms 内，目前仍需要对 GPUI 平台层打补丁，首次运行和加载临界点取消尚未稳定。现有数据不足以支持整体迁移。

## 试用与证据

- [常规包 ZIP](../../release/gpui-startup/SearchDBPad-GPUI-0.5.0-preview.5-x64.zip) 和 [EXE](../../release/gpui-startup/searchdbpad-gpui.exe) 使用官方框架。[并行启动实验包 ZIP](../../release/gpui-startup/parallel/SearchDBPad-GPUI-0.5.0-preview.5-x64.zip) 和 [EXE](../../release/gpui-startup/parallel/searchdbpad-gpui.exe) 包含平台补丁。文件同名，分目录试用。包内无测试数据，连接步骤和订单 DSL 见[说明](../../native/gpui-preview/README.md)。
- [离线对照页](../../release/gpui-startup/evidence/index.html)支持切换版本、逐次启动、取消长尾筛选、截图和包校验。保留同目录的 `data.js` 与子目录。另有[汇总 JSON](../../release/gpui-startup/evidence/summary.json)、[常规原始样本](../../release/gpui-startup/evidence/stock/raw/)、[实验原始样本](../../release/gpui-startup/evidence/parallel/raw/)、[检查日志](../../release/gpui-startup/evidence/checks/)。
- [浅色订单](../../release/gpui-startup/evidence/stock/desktop/gp-orders-light-1366x768.png)、[深色订单](../../release/gpui-startup/evidence/parallel/desktop/gp-orders-dark-1536x864.png)、[窄窗](../../release/gpui-startup/evidence/stock/desktop/gp-orders-light-670x470.png)、[加载](../../release/gpui-startup/evidence/stock/desktop/gp-loading.png)、[模拟组词](../../release/gpui-startup/evidence/parallel/desktop/gp-preedit.png)、[模拟万行末尾](../../release/gpui-startup/evidence/parallel/desktop/gp-10000-end.png)。

## 结果

本轮两个版本各测两批，顺序为常规、实验、两版压力测试、实验、常规。每批独立 ES 8.6.1 节点，5 个新进程，第 5 个进程执行查询和取消，各预热 3 次再测 30 次。空闲至少 60 秒后统计整个进程树。每版合计 10 次启动、60 次热查询、60 次常规取消。所有正式帧记录均为 RTX 5070 Laptop GPU 硬件渲染，125% 缩放，未禁用 GPU 或清系统缓存。窗口约 1366 × 768 逻辑像素。计时用同源 release 探针，实际分发文件无探针，另做实窗验收。

时间单位为 ms，每格为中位数 / P95。两批原始数据合并排序后取第 ⌈0.95 × n⌉ 项，10 次启动的 P95 等于最大值。

| 指标 | 常规 | 并行实验 |
|---|---:|---:|
| 工作台首帧回调 | 935.39 / 1002.66 | 728.09 / 779.81 |
| 编辑器可输入 | 935.98 / 1003.26 | 728.69 / 780.46 |
| 已连接且目标可查询 | 1001.29 / 1074.43 | 792.46 / 858.36 |
| 驱动观察到可查 | 1012.48 / 1086.04 | 798.40 / 873.10 |
| 热查询 | 14.19 / 17.18 | 15.26 / 17.86 |
| 常规取消 | 7.39 / 9.21 | 7.21 / 9.07 |
| 其中客户端 HTTP 断开 | 0.66 / 1.41 | 0.82 / 1.86 |
| 含外部驱动的查询 | 30.75 / 31.96 | 30.86 / 31.78 |
| 含外部驱动的取消 | 20.54 / 23.90 | 19.45 / 22.90 |

- 实验包可输入中位数缩短 207.29 ms，约 22.1%。常规 0/10、实验 10/10 达到 800 ms。两版正式样本的查询 P95 ≤25 ms、取消 P95 ≤20 ms。常规有一次取消 33.49 ms，实验有一次查询 37.02 ms。
- 此前桌面验收对各探针的首次拉起为 2098.11 / 1578.06 ms。单独压力测试的启动为 1280.17 / 803.08 ms。两项均在正式样本之外，有其他检查在同机运行，未视为干净机冷启动。不能承诺首次启动达到 800 ms。
- 从外部创建进程前开始计时。首帧采用工作台 Render 之后的下一帧回调，可输入检查编辑器焦点，随后自动填写地址、连接、选择目标并等待 Mapping 和可执行帧。没有做光学上屏或逐次实体按键延迟测量。热查询使用 `sdbp-orders-a` 的 `match_all`、size 20、1 条命中，订单正确性另验。应用计时从运行或停止方法进入，到终态渲染后的下一帧回调。外部计时还包含写入命令和轮询，不能混用。
- 每批空闲时进程树均只有一个进程，以下单位为 MiB。内存为两个样本的中位数 / 较大值，样本数过少，P95 即较大值。私有提交与工作集不是同一口径，显存另计。

| 版本 | 工作集 | 私有提交 | 专用显存 | 共享显存 | ZIP / EXE |
|---|---:|---:|---:|---:|---:|
| 常规 | 126.13 / 126.23 | 115.04 / 115.96 | 42.92 / 42.92 | 1.59 / 1.60 | 19.89 / 48.82 |
| 实验 | 125.44 / 125.51 | 113.22 / 113.52 | 42.92 / 42.92 | 1.59 / 1.60 | 19.99 / 49.09 |

两版均低于 150 MiB。参照[同机 GPU 开启的前轮三端对照](2026-12-23-gpui-workbench.md)，Electron 可输入 2747.4 ms、工作集 529.56 MiB，Tauri + Vue 3 的 DOM 可写 1499.9 ms、内容绘制 2085.1 ms、工作集 483.15 MiB。Tauri 热查询 P95 为 15.60 ms，取消 9.00 ms。本轮未重测两端，自动化终点和功能量有差别，多进程工作集相加可能重复计入共享页。旧版关闭 GPU 的结果未纳入对照。

## 取消长尾

另外每版做 3 次取消预热与 90 次交错取消。每次均等到代理收到 ES 成功响应后暂不转发，再触发停止。按应用界面恢复和代理观测 HTTP 断开的较晚时间计。**仅证实客户端取消及断开，未验证服务端任务终止。** 临界组按固定序列在运行命令发出后约 23–41 ms 触发，覆盖 32 ms 加载计时器附近。实际触发间隔受调度影响，逐条记录在 `elapsed`。

| 时机 | 每版样本 | 常规中位数 / P95 | 实验中位数 / P95 | 超过 20 ms 常规 / 实验 |
|---|---:|---:|---:|---:|
| 收到响应立即停止 | 30 | 7.15 / 8.92 | 7.28 / 9.40 | 0 / 0 |
| 加载临界点 | 30 | 8.50 / 33.47 | 8.72 / 33.52 | 4 / 11 |
| 已呈现只读加载帧后 Esc | 30 | 16.74 / 17.14 | 16.73 / 16.89 | 1 / 1 |
| 合计 | 90 | 8.79 / 31.84 | 9.54 / 32.05 | 5 / 12 |

17 次超过目标的样本都已创建加载副本。工作线程在 0.09–0.22 ms 内结束，HTTP 断开用时 0.65–1.72 ms，终态 Render 至下一帧回调又用 16.07–16.74 ms。最慢样本还在工作完成到 UI 处理之间等了约 16 ms。两组临界取消实际进入加载态的数量为 11 和 14，不能据此把差异归因于启动补丁。下一步先分析加载时的队列调度和焦点切换，保持终态计时不变。

## 为何尝试并行启动

[诊断脚本](../../tests/gpui/trace-startup.cjs)在项目临时目录复制平台和渲染 crate，只记时间和消息号。以下是每种方案 5 个新进程的中位数，单位 ms。先定位瓶颈再做改动，各组按顺序运行，带插桩。这些阶段可能相互包含或重叠，不能相加推算总耗时。

| 诊断版本 | D3D11 设备 | 主动初始化文本服务 | WM_ACTIVATE | 窗口放置 | 可输入 |
|---|---:|---:|---:|---:|---:|
| 原始流程 | 474.34 | 无 | 313.07 | 337.35 | 1076.03 |
| 主线程顺序预热 | 446.04 | 263.02 | 36.63 | 55.54 | 980.42 |
| 后台线程预热文本服务 | 468.10 | 151.67 | 180.79 | 204.74 | 903.34 |
| 后台创建设备，主线程预热文本服务 | 468.36 | 272.49 | 35.80 | 54.85 | 728.97 |

[WM_ACTIVATE](https://learn.microsoft.com/en-us/windows/win32/inputdev/wm-activate) 的默认处理涉及键盘焦点。这里测到的是含嵌套消息在内的总耗时，不能把 313 ms 全部归到某个输入法。顺序预热把等待提前，后台创建显卡设备才让两段工作真正重叠。诊断工具生成的日志与探针哈希见 [trace](../../release/gpui-startup/evidence/trace/)，数值时间线见汇总中的 `traces.*.stages`。

**实验版的成本**是维护 GPUI 私有代码补丁。[parallel.ps1](../../native/gpui-preview/parallel.ps1) 对 `gpui_platform_windows 0.3.0` 的原始归档做 SHA-256 检查，解到新工作区，仅该副本启用 Windows TextServices 绑定并替换首次设备创建入口。独立锁文件只把这一个包改成本地来源。上游缓存、原版框架和主程序入口均保留。

[parallel.rs](../../native/gpui-preview/parallel.rs) 让新线程创建可移动的图形会话，交回后由原线程建窗、创建交换链和呈现。UI 线程负责 [ITfThreadMgr 激活与配对释放](https://learn.microsoft.com/en-us/windows/win32/api/msctf/nf-msctf-itfthreadmgr-activate)，没有切换输入法。考虑 [DXGI 多线程等待风险](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/d3d10-graphics-programming-guide-dxgi)，实验包在等待线程退出时允许 [PeekMessageW 分派同步消息](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-peekmessagew)，保留排队输入。线程创建失败或工作线程返回错误时重试原初始化。等待异常或单次等待超 30 秒会向 GPUI 返回启动失败。诊断试验使用了直接等待，实际试用包增加了上述处理。此方案仍使用平台内部的 Win32 unsafe 调用，尚未覆盖不同驱动、设备丢失、远程桌面、不同输入法和休眠恢复。**推荐常规包试用，实验包只用于技术对照**。

## 交互与正确性

| 层次 | 本轮实际验证 |
|---|---|
| ES 8.6.1 实服 | 每次新目录、回环端口检查和随机集群名核验。两版均通过 V1/N2 查询、空结果及恢复。合成 14 笔订单，按失败状态和最近一天过滤，命中 12、返回 10。逐项校验 ORD-20716 至 ORD-20707、时间排序、中文、数组、null 和缺字段。地区查询只提交一次，命中预期 5 笔北京订单。 |
| Windows 桌面 | 两版各 18 项通过，各保存 19 张 PNG。实际缩放 125%，浅色与深色、670 × 470 窄窗、字段抽屉、三条分隔线、资源和字段、插入、执行、文档展开和 JSON 复用。键盘走 GPUI 分发，分隔拖动和字符投递为指定测试窗的 Win32 消息。 |
| 模拟 | 代理拒绝 403、模拟 10,000 行的首段、中段和末段虚拟化、编辑器预编辑和确认。无探针单文件 EXE 另走模拟 ES、OpenSearch 2.14 和 SolrCloud 9.6.1，检查渲染标记、主键列及正常退出。未据此认定其他版本实服兼容。 |
| 未实测 | 实体键盘操作、搜狗或微软拼音候选窗和位置、不同显示器间 DPI 切换、干净 Windows、真实大结果传输以及服务器任务停止。 |

### 加载时丢失撤销记录

用保留的 preview.4 探针对照。提交“北京”后，执行前 Ctrl+Z 和 Ctrl+Y 正常，进入只读加载后，无论成功还是 Esc 取消，Ctrl+Z 都未删除该次提交。[旧版记录](../../release/gpui-startup/evidence/trace/old-desktop.json)的两条失败保留在 `desktop.undo`。

Kit 1.1 的编辑状态在切换只读时清空历史。[新版](../../native/gpui-preview/src/view.rs)仅在加载需要渲染时创建只读展示副本，复制当时的正文、选区及滚动位置。原编辑器保留历史，终态仅在副本仍持有焦点时恢复焦点。组词中不替换编辑器。快速响应保留原先的合并刷新与旧结果保护。两版在同样的成功和取消步骤后均能撤销至空引号并重做，期间未多发查询。

[人工模式](../../tests/gpui/input-session.cjs)只预填固定模板并定位光标，随后最多观察三分钟。编辑器只报告输入分类、组词状态和结果是否匹配。代理只向节点转发重新生成的固定地区查询。用真实键盘两次输入 beijing 并选“北京”，两次之间按 Ctrl+Z，各步骤停留约一秒，再按 Ctrl+Enter。人工观察候选窗位置与输入法名称。自动化 `InputCheck` 只验证模拟组词和实服查询链路，不能替代这一步。

## 复测

本轮 [离线页验收](../../release/gpui-startup/evidence/checks/viewer.json) 使用项目内 Electron 的离屏窗口。按实际内容宽度 1222、671、391 px 检查，两版本均无整页横向溢出。逐组核对取消样本、超时计数、包链接数量和 38 张图的解码。验证时 libpng 提示部分图片内嵌的 sRGB 配置异常，图片均能显示。早期检查在离屏懒加载阶段超时，改为直接加载当前选图。125% 缩放时实际视口和请求宽度相差 1–2 px，脚本同时记录两者并对照实际可用宽度检查溢出。

[清理复核](../../release/gpui-startup/evidence/checks/cleanup.txt)确认采样的 47 个 GPUI PID 无匹配残留，19325 与 19425 无监听。[包清单检查](../../release/gpui-startup/evidence/checks/hashes.log)覆盖前两阶段、GPUI 前两轮及本轮两个版本的 15 个文件。本轮未迁移连接、修改默认入口或发布。构建时项目内临时目录和测量原始文件保留以便复核。

Windows x64、PowerShell 7、Node 22.22.0、npm 10、项目内 Rust 1.100.1 GNU、缓存中的 GPUI 0.3.0、GPUI Kit 1.1.0。沿用项目中的 GCC 和系统 D3DCompiler_47 生成 16 份 DXBC，无需全局安装。两个 ZIP 均只含一个未签名 EXE。运行需要系统 D3D11、DXGI、DirectWrite 与系统 TLS，无 WebView。

```powershell
# 项目根目录。构建会更新本轮输出。需要本机已有的项目隔离工具链和 ES 8.6.1。
pwsh -NoProfile -File native/gpui-preview/windows.ps1 -Package
pwsh -NoProfile -File native/gpui-preview/windows.ps1 -Package -ParallelStartup
node --test tests/gpui/input-session.test.cjs
pwsh -NoProfile -File tests/gpui/startup.ps1

# 可单独复测。Input 需要本人在测试窗口输入。
pwsh -NoProfile -File tests/gpui/gp.ps1 -Mode Stress
pwsh -NoProfile -File tests/gpui/gp.ps1 -Mode Input -Executable .orca/gpui-startup/parallel/searchdbpad-gpui-probe.exe
```

构建脚本对两版分别做 fmt、release check、6 项 Rust 测试、Clippy 严格警告检查、探针和试用版构建、ZIP 条目和哈希回读。补丁文件另跑 `rustfmt --edition 2024 --check native/gpui-preview/parallel.rs`。V1 核心 11 项和 N2 传输 13 项测试、两工作区的 fmt / check / Clippy、`node native/wire/check.mjs`、人工观测逻辑 19 项测试通过。`npm run typecheck`、`npm test`（343 项）、`npm run build`、`npm run pack -- --publish never --config.electronDist=node_modules/electron/dist --config.directories.output=.orca/gpui-startup/pack` 通过。Vite 有大分块提醒，Electron 使用默认图标且跳过签名。

如需重做四组定位实验，在加载 [windows.ps1](../../native/gpui-preview/windows.ps1) 同样的工具链、Cargo 缓存与着色器环境后，依次执行 `node tests/gpui/trace-startup.cjs`，分别不加参数、加 `--text-services`、加 `--text-services --tsf-worker`、加 `--text-services --gpu-worker`。每次对输出目录的探针运行 `pwsh -NoProfile -File tests/gpui/gp.ps1 -Mode Trace -Executable <探针路径>`。旧版复现用 `-Mode Desktop -Executable .orca/gpui-next/recorded/searchdbpad-gpui-probe.exe`。以下汇总命令引用本机旧版桌面及四组定位实验编号，新实验须替换对应编号。本轮原始文件随 `release/` 被 Git 忽略。

```powershell
node tests/gpui/startup.cjs sdbp-5c6f714539a2412dbc2ce484f001c29f sdbp-98a6672f2b874d25be674877f20a7358 sdbp-b8e2f38bc54645ba99ede1f77f9a604b sdbp-302a82d6ed034d6db9ad450ace49bcd1 sdbp-117d75250c4d45a4ba4367c485fb4762
& node_modules/electron/dist/electron.exe tests/gpui/verify-startup.cjs
```

# SearchDBPad 第二阶段 · 工作台预览

2026-12-23 · Windows x64 · 以 `f523a9e` 为起点的本地预览 `0.5.0-preview.2`

**继续以 Electron 为主客户端。** 两端均已跑通“查找近一天失败订单”。原生预览在本机启动更快，空闲内存与 Electron 接近。原生端保留只读范围，下一批查询比较和模板仍以 Electron 为主。没有发布、切换默认安装或迁移原有数据。

## 试用与证据

本机构建在仓库根目录的 `release/phase2-preview/`，与第一阶段并列。发布目录和本机证据不进入版本库。两个应用都未签名，根目录 `package.json` 保留 0.4.1。

| 文件 | 用途与依赖 |
|---|---|
| `SearchDBPad-Workbench-Preview-0.5.0-preview.2-portable.exe` | 79.29 MiB，含 Electron 32.3.3，双击启动。使用独立的 SearchDBPad-Workbench-Preview 配置。保留写入、导入导出等既有能力，建议用测试连接体验 |
| `win-unpacked/SearchDBPad-Workbench-Preview.exe` | 直接从完整解包目录启动。ASAR 实测使用同目录的 resources/app.asar |
| `SearchDBPad-Native-Preview-0.5.0-preview.2-x64.zip` | 5.44 MiB，依赖机器已有的 WebView2 x64。解压后保留同目录的 WebView2Loader.dll，运行 searchdbpad-native.exe。也可直接从 native/ 子目录运行 |
| `evidence/index.html` | 双击离线查看 44 张精选截图、原始采样及引擎检查。可切换两端、窗口大小和缩放。保留 evidence 下的相对路径 |
| `evidence/orders.json` | 合成订单查询正文，可以复制给 Electron，或通过原生版“文件 → 打开查询”选取并确认替换。不会自动执行 |
| `SHA256SUMS.txt` | 两个试用包、解包 EXE、ASAR、原生 EXE 和 DLL 的 SHA-256 |

本轮两个试用包的 SHA-256 如下。

```text
58fc1a7ee01bed39879e0863694004d55f1ffeea5be47ba8ad691d54598e4e4d  SearchDBPad-Workbench-Preview-0.5.0-preview.2-portable.exe
ac8bb78fc029052465073a80ff83bda5b797151bf1a260bf91ec16e773df215d  SearchDBPad-Native-Preview-0.5.0-preview.2-x64.zip
```

测试节点均已关闭。包内不含引擎、连接、订单数据或测试配置。下列命中数适用于[隔离测试脚本](../../tests/live/README.md)生成的样例。使用其他连接时请按实际索引和字段调整。

## 查订单

1. 在左栏选择连接，筛选并打开 `orders`。从资源树直接进入查询时不会先取文档，切到“文档”才请求第一页。顶部显示连接、引擎、目标、操作和状态。点连接名看健康详情。“支持写入”取自适配器能力，具体账号和资源权限由服务器检查。
2. 在 Electron 按 **Alt+F** 按字段名或类型筛选。试搜 `delivery.region`，再将 `status` 插入查询光标处。DSL 跨索引后点“读取字段”请求实际目标的 Mapping。Schema 读取失败可重试或继续手写。
3. 输入以下内容，按 **Ctrl+Enter**。14 条样例中 1 条已付款、1 条失败超过一天，命中 12 条，默认返回 10 条，第一条为 `ORD-20716`。

```json
{
  "query": {
    "bool": {
      "filter": [
        { "term": { "status": "failed" } },
        { "range": { "created_at": { "gte": "now-1d" } } }
      ]
    }
  },
  "sort": [{ "created_at": "desc" }]
}
```

4. 固定 `status` 列，拖动表头边缘，比较 `reason` 的缺失值和 `null`，再展开一行。切换表格与 JSON 不增加搜索请求。Electron 显示客户端收到的响应对象，原生端显示 V1 规范化结果。查询状态区分精确总数、下界、本次返回量、引擎耗时与客户端请求耗时。
5. 分隔线可拖动、键盘调整和双击复位。两侧可收起，中间编辑区和结果可分别收起。窄空间用字段抽屉。Electron 记忆两侧宽度、两侧显隐和 DSL / 表单的分隔比例，列配置只驻留内存。运行中点停止，Electron 可按 **Ctrl+.**，原生端可按 **Esc**。

## 实现边界

- [Electron 布局](../../src/renderer/pages/WorkspacePage.tsx)、[资源树](../../src/renderer/components/ResourceTree.tsx)、[查询容器](../../src/renderer/components/QueryFrame.tsx)、[结果表](../../src/renderer/components/QueryResults.tsx)和[布局偏好](../../src/renderer/stores/layout.store.ts)沿用 React、Ant Design、Monaco 和 Zustand。设置、编辑弹窗、任务入口和 Vue 预览共用或引用[主题变量](../../src/renderer/styles/tokens.css)。没有新增 Electron IPC、依赖或特权接口。
- [工作区状态](../../src/renderer/stores/workspace.store.ts)保留连接与目标隔离、正文存储选择、历史摘要、收藏、恢复和取消的保护。切换资源时重建导入表单，切换查询标签时隔离 Monaco 的撤销栈。默认草稿限本次会话，历史只记摘要。布局偏好不含查询、字段名或结果。
- [N2 传输层](../../native/transport/README.md)沿用 V1 契约，用 Tokio 和 reqwest 在 Rust 会话中完成连接、资源、Schema、实际查询和取消。按连接、目标和序号匹配请求。ES/OpenSearch 使用索引、Mapping、DSL，Solr 使用 Core 或 Collection、Schema、原生参数、有序多条 `fq` 和 `uniqueKey`。明文 HTTP 仅限回环，其他地址需受信 HTTPS。可选 Basic，凭据仅在会话中使用。
- [独立 Tauri 2 + Vue 3 应用](../../native/preview/README.md)采用 `com.searchdbpad.native.preview` 和 InPrivate WebView2。[窗口权限](../../native/preview/src-tauri/capabilities/workbench.json)仅开放连接、资源、Schema、查询、取消和菜单事件订阅。文件由 Rust 原生选择器读取，页面不能指定路径。未开放通用 HTTP、shell 或文件插件。
- 原生端支持单个具体目标和受限的查询语法，返回上限 8 MiB，文件上限 256 KiB。当前使用文本编辑器，连接、主题和布局仅本次有效。未接入 Monaco、跨目标、历史、持久草稿、收藏、列配置、完整聚合响应、管理和写入。这些工作继续使用 Electron。

## 验收记录

所有接口样例均为合成数据。最终 Electron ASAR 使用 `index-CAp7BFmB.js`，SHA-256 为 `2d6a58bbbb553f258d118d96817d19cdbec50a69647f103c95ba5d95fba881ad`。矩阵记录 160 次通过，含各版本重复项目、重启和未知版本文件保护。原生窗口另测。离线验收页经 Electron 实测，可切换两端的 8 组视图，缩略图可解码，670 px 宽页面未横向溢出。运行编号和原始采样可在本机 `evidence/summary.json` 和对应子目录回查。

| 证据 | 结果与范围 |
|---|---|
| 静态检查与构建 | Node 22.22.0。根目录 `npm run typecheck`、`npm test`（31 文件，343 项）、`npm run build` 通过。Vite 仍提示 CJS API 弃用和主包大于 500 kB。Vue 独立类型检查和生产构建通过 |
| Rust 与契约 | `node native/wire/check.mjs` 通过，3 种引擎、21 个能力和 14 个错误码。Cargo fmt、check、build、test、Clippy 通过。核心 11、ES 8 探针 2、N2 单元与回环 13、N3 文件测试 2，共 28 项 |
| 真实 ES 与 N2 | 6.2.4、6.3.2、6.6.1-tianditu 各 33 项，8.6.1 共 36 项。核对资源、Mapping、请求、ID、命中、排序、总数关系、取消回执与 HTTP 断开。ES 8 另跑第一阶段[固定样例](../../native/probes/es8-readonly/case.json)，目标 sdbp-orders-c，ID 1，sku 000777，count 与排序值均为 3，总数 1 且精确 |
| 真实 ES 权限 | 8.6.1 独立临时用户，5 项通过。未认证 401、受限目标 403、允许目标查询、连接密码使用与脱敏。Electron 和 Rust N2 覆盖真实鉴权，Tauri 窗口的 403 另由代理模拟 |
| 模拟服务 | Electron 与 N2 共 20 项，含 OpenSearch 1.3.0 / 2.14.0、Solr 8.11.2 Core / 9.6.1 Collection、失败后能力限制和存储回归。Electron 窗口操作覆盖 OpenSearch 2、Solr 9，Tauri 窗口另测全部四项模拟版本。未执行真实 OpenSearch 或 Solr 服务验收 |
| 真实 Electron 窗口 | 操作打包后的主进程、preload 和渲染层。覆盖分隔拖动、重启、主题、Tab、键盘运行与停止、加载、空结果、报错重试、迟到响应、跨目标、单次搜索复用、历史清理确认和取消删除索引。验证导入表单切换，不执行数据导入 |
| 真实 Tauri 窗口 | 发布构建连接 ES 8.6.1，固定样例及订单样例通过。另测离线启动、菜单、选取和取消文件、确认替换不执行、退出、加载、空结果、模拟 403、停止及断开。以空运行时目录模拟缺少 WebView2，出现中文安装提示并退出 |
| 两端尺寸 | 1366×768 和 1920×1080，各 100% 与 150%。Electron 使用页面缩放，WebView2 使用设备指标模拟。1366×768 的 150% 档按 911×512 CSS 像素渲染，WebView2 原图因取整为 1367×768。检查当前目标、运行按钮和查询结果可达。未切换 Windows 显示设置，物理多屏及硬件加速另验 |
| Windows 包 | `npm run pack` 通过，最后用 `npm run dist:portable` 重新生成解包目录和便携版。143 个构建文件、元数据和生产 CSP 校验通过。两个 EXE 用独立临时配置分别核对窗口响应、子进程、存储目录和正常退出。原生 ZIP 内两个文件已与解包目录逐项核对 |
| 隔离及收尾 | 每次新建配置、数据、日志和临时目录，仅操作校验过随机集群标识的节点。所有本轮 ES 进程已停止，14 个 HTTP 和 transport 测试端口均无监听。第一阶段便携包哈希复核一致。原始测试目录保留在忽略的 .orca/live 下，不随包分发 |

## 本机性能与取舍

同一台 Windows x64、同一套 ES 8.6.1 分发和相同合成文档，分别启动隔离单节点。计时用 `sdbp-orders-a`、默认 `match_all` 和 `size: 20`，只命中 1 条。每端 5 次新进程和新配置，保留 OS 缓存。第 5 次先各预热 3 次，再记录 30 次查询和 30 次取消。P95 取升序第 29 项。空闲 60 秒取一次工作集总和，Electron 4 个进程，原生主进程及 6 个 WebView2 后代，可能重复计算共享页。

| 生产构建 | 启动中位数 ms | 空闲 MiB | 热查询中位数 / P95 ms | 取消中位数 / P95 ms |
|---|---:|---:|---:|---:|
| Electron 0.4.1，2b3d199 | 2492 | 476.3 | 41.25 / 46.20 | 22.39 / 31.92 |
| Electron 第二阶段 | 2500 | 478.2 | 35.25 / 39.20 | 24.69 / 37.21 |
| 原生只读预览 | 1501 | 480.9 | 19.00 / 21.00 | 9.95 / 12.30 |

- 启动计到编辑器可输入。Electron 用生产构建和测试连接进入 Monaco，未计便携包自解压。原生端包含自动化连接 WebView2、录入地址和选目标，使用文本框。两端均以出现命中且运行按钮恢复为查询完成点。运行时、渲染、编辑器、自动化及功能量有差异。
- 取消计到界面恢复和客户端 HTTP 断开两者都完成。代理暂缓返回真实结果，ES 可能已经完成查询。没有测服务端任务终止。0.4.1 用切换目标取消，其余两端使用停止。新版 Electron 取消 P95 比旧版多 5.29 ms，约 16.6%，应在相同操作路径下复测。
- 相对第二阶段 Electron，原生端启动中位数缩短约 40%，空闲工作集增加 2.7 MiB，两项 P95 均较低。数值达到[路线图](../plans/2026-12-22-search-workbench-upgrade-roadmap.md)提出的性能参考线。现有结果只支持保留原生只读验证。还需真实 OpenSearch / Solr、远程 TLS、更多机器和功能接近时的重复测试。干净 Windows、安装升级和旧数据迁移留待独立验收。

## 复测

1. 在仓库根目录准备 Node 和依赖，执行 `npm run typecheck`、`npm test`、`npm run build`。用以下 PowerShell 7 参数单独打包。会更新第二阶段输出目录，保留第一阶段目录。

```powershell
New-Item -ItemType Directory -Path .orca -Force | Out-Null
$options = @(
  '--publish', 'never',
  '--config.electronDist=node_modules/electron/dist',
  '--config.directories.output=release/phase2-preview',
  '--config.appId=com.searchdbpad.workbench.preview',
  '--config.productName=SearchDBPad-Workbench-Preview',
  '--config.extraMetadata.productName=SearchDBPad-Workbench-Preview',
  '--config.extraMetadata.name=searchdbpad-workbench-preview',
  '--config.extraMetadata.version=0.5.0-preview.2'
)
foreach ($phase in 'pack','dist:portable') {
  $log = ".orca/phase2-" + $phase.Replace(':','-') + '.log'
  npm run $phase -- @options *> $log
  Get-Content $log -Tail 13
  if($LASTEXITCODE){throw "$phase failed"}
}
node tests/live/check-preview.cjs
.\tests\live\smoke-preview.ps1
```

2. 按 [N1](../../native/README.md)、[N2](../../native/transport/README.md) 和 [N3](../../native/preview/README.md) 分别构建。本机未在常用位置找到可用的 MSVC 和 Windows SDK，沿用隔离的 Rust 1.100.1 Windows GNU 工具链，N2 配 MSYS2 GNU binutils，N3 配 w64devkit，WebView2 159.0.4402.72。不同工具链使用独立目标目录，测试 CLI 和探针按说明放在各自默认 target/debug 下。
3. 按 [Electron 实服、模拟与性能复测](../../tests/live/README.md)执行。矩阵使用 `-Phase2Asar -NativeTransport`，ES 8 的 ui 再加 `-NativeProbe`。auth 使用临时账号。按 [原生窗口脚本](../../tests/native-ui/README.md)执行模拟、ES 8 及基准，菜单和缺运行时模拟见原生应用说明。性能复测单独运行，避开并发构建。

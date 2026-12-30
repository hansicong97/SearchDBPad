# SearchDBPad Native · GPUI 客户端

Windows x64 正式版 [1.0.2](../../docs/releases/v1.0.2.md) 由 Rust、GPUI 和 D3D11 构建。它复用 [V1 核心](../README.md)、[N2 会话及桌面能力](../transport/README.md) 与[原生桌面服务](../desktop/README.md)。[本轮验证](../../docs/plans/v1.0.2-verification.md)与[历史 RC 验收](../../docs/releases/2026-12-24-gpui-rc2.md)分开记录。Windows 仅交付常规 GPUI。参见[查询与恢复](../../docs/plans/v1.0.2-query-recovery.md)和 [V8 工作台](../../docs/plans/2026-12-24-v8-native.md)。

## 试用与回退

日常打包见 `release/windows/latest.json` 指向的批次目录。另有 `release/gpui-rc2/` 保留完整对照实验及原构建。优先解压 `SearchDBPad-GPUI-1.0.2-x64.zip` 到新目录，运行其中唯一的 `searchdbpad-gpui.exe`。可用同目录的 `SHA256SUMS.txt` 核对散列。独立安装程序为 `SearchDBPad-Native-1.0.2-x64-Setup.exe`。两个包都未签名。需要 Windows x64、D3D11、DirectWrite 和系统 DLL，无需安装 Node、Rust、WebView2 或搜索引擎。`release/gpui-rc2/parallel/` 只供测试并行启动补丁，单独解压。

安装版和便携版共享当前 Windows 账户下的 `%LOCALAPPDATA%\SearchDBPad.Native`，不会扫描或转换 Electron、Tauri 的文件。旧版无法识别新版专有数据。切换程序前先完成或停止文件任务并保存工作。卸载保留原生库。服务端已提交的更改不随程序回退。

## 从连接到查询

首页点新建打开居中连接窗。可选择仅保存、保存并连接或临时连接。点击索引默认浏览 50 条。可应用筛选与排序，再通过「DSL 查询」或「Solr 参数」复制已应用请求到独立标签。浏览筛选不记历史或收藏。展开索引，点击「收藏」进入可搜索的列表。点 K 或 Alt+Home 返回首页。齿轮打开设置，更多选项在「本机数据与帮助」。

首次打开时筛选收起。展开后可为第 2 至 4 行选择「且」或「或」，先算「且」。收起保留未提交的输入，刷新和表头排序只用上次提交的条件。查询失败时可以重试，或用同一标签上次成功的条件重新读取。停止后请等「重新查询」可用。提交后不再展示旧记录，重新打开详情后才可带入管理。

Solr 的 q 单独限制匹配范围。fq 每行一条，简单的 `字段:值` 支持组合。设置中的「Solr 匹配总数」只影响新开的 Solr 9 浏览标签。默认跟随服务端，允许近似的阈值为 1 至 2147483646。点击「完成」保存。复制到独立查询时会单独说明浏览使用的计数参数，手动运行不自动添加。

1. 选择 Elasticsearch、OpenSearch 或 Solr，填地址。Solr 基址包含 `/solr`。支持无认证与 Basic。推荐 HTTPS。仅回环 HTTP 允许 Basic，远程明文 HTTP 只允许匿名并须当次确认。私有 HTTPS 可手动选择单份公共 PEM 证书，独立核对 SHA-256 后仅为当前连接信任，仍校验主机名。起始状态只读。**测试连接**不会打开工作会话。
2. 连接后点资源名。**Ctrl+L** 定位完整目标，输入后按 Enter。ES / OpenSearch 可读具体索引、别名、逗号列表或前缀匹配，写操作要求明确目标。目录受限时仅能输入单个已知目标查询。Solr 使用一个 Collection 或 Core。**Alt+F** 搜索字段路径或类型，点击插入光标处。Schema 不可读时仍可手写查询。
3. 在多行 JSON 编辑器输入查询。按 **Ctrl+Shift+F** 格式化，保留键顺序、数字原文、字符串转义和选区。遇到非法 JSON、重复键、精度风险或格式化后超过 256 KiB，保留原文。字段插入支持一个光标或选区，格式化与插入均可单独撤销。中文组词时先完成选词，再按 **Ctrl+Enter** 运行。用 **Esc** 或停止按钮取消。请求立即发出并锁定目标。短请求会合并刷新，减少空表闪烁。加载画面用只读副本保留原编辑器的撤销历史。查询结束后可按 **Ctrl+Z** 撤销、**Ctrl+Y** 重做。若在该帧前改动正文，完成时会保留新文本并忽略旧查询结果。下面的例子适用于隔离测试脚本生成的 `orders` 数据。试用包未内置引擎或数据，验收结束时节点已停止。

```json
{
  "query": { "bool": {
    "filter": [
      { "term": { "status": "failed" } },
      { "range": { "created_at": { "gte": "now-1d" } } }
    ]
  } },
  "sort": [{ "created_at": "desc" }]
}
```
4. 点记录编号或选中后打开「记录详情」。先看字段和值，嵌套内容可以切到原始 JSON。**表格 / JSON** 切换共用一次响应。JSON 可复制，保留键序与数字原文，会进入系统剪贴板。表格一次显示最多 32 个字段，支持选列、固定、拖宽和横向滚动。**Ctrl+Alt+Home / End** 定位首尾。长字符串在单元格中截短，超出安全范围的整数用文本表示。「至少匹配」表示仅知下界。「结果可能不完整」的记录只供查看，请重试后再操作。
5. 拖动分隔线，双击复位。点连接树或右上角资源信息按钮切换侧栏，宽度小于 1040 逻辑像素时使用字段抽屉。**文件 → 设置**、**F1** 或 **Ctrl+,** 可切换跟随系统、浅色和深色，也可恢复默认分栏。主题和分隔位置随独立原生库保存。

### 多连接

- 左上角点 **＋ 新建** 或按 **Ctrl+N** 打开空表单。可以填临时别名，例如“北京订单”。重复名称仍有编号。每个新连接均从未认证的本机默认地址和空目标开始，点击测试或连接后才会访问服务。
- 有两个或更多连接时，点击顶部连接栏或用 **Ctrl+PageUp / Ctrl+PageDown** 循环切换。连接过多时用右侧箭头翻页。每个连接留有自己的查询标签、资源和字段、焦点、面板显隐和执行状态。分隔比例与主题共用。
- 不同连接可以同时执行查询。切换不会自动查询或停止。要停止后台查询，先切到标有“运行中”的连接，必要时点右上的“查询 N 运行中”，再按 **Esc**。
- 点击顶部连接设置。重连会立即撤销旧会话，连接失败也要重新连接并选择目标。别名和 DSL 草稿仍在。修改地址或用户名、切换引擎或连接、关闭 Basic、返回列表或提交时会丢弃密码输入框和它的撤销记录。已连接的会话仍用自己的认证信息发送请求。不要将凭据写进地址、别名或查询。
- 在工具栏点击 **关闭连接**，确认后会丢弃该连接的全部查询和结果，并中断该连接正在进行的请求。**Esc** 可以保留。关闭最后一个连接会新建空白工作区。关闭窗口时应先检查未保存的内容和运行中的任务，出现退出提示可返回工作台。

### 同一连接下的标签

- 点击标签栏的加号或按 **Ctrl+T** 新建。新页沿用当前目标，正文使用该引擎的默认查询。**Ctrl+Tab / Ctrl+Shift+Tab** 前后切换。每页独立保留字段筛选、编辑器、选区、撤销和重做、结果、文档详情及执行状态。组词中的快捷键受保护，请先选词再切页。
- N2 每个会话同一时间执行一个查询。其他标签仍可选目标和编辑。点击右上角“查询 N 运行中”返回执行页，按 **Esc** 停止。其他页的 Esc 不会取消它。执行期间连接设置锁定。
- 点击 × 或按 **Ctrl+W** 关闭。正文不同于默认值或查询在途时需确认，按 **Esc** 保留。确认停止并关闭后，等后台任务结束才移除。关闭最后一页会创建一张未选目标的新页。
- 重新连接或切换引擎清空当前连接下所有页的目标、字段和结果。每页分别保留 DSL 和 Solr 参数草稿。已保存连接可按需启用草稿恢复，重启后仍须手动连接和执行。结果和原始响应留在内存。

### 复用、对比和管理

- **Ctrl+K** 打开连接库，可建分组、保存、筛选、移动、忘记口令和删除。更换引擎、地址或账号需另存，旧记录不随新地址迁移。临时会话不写库。只有明确勾选才记住 Basic 密码。库被占用或损坏时保留原件并提示临时模式。
- **Ctrl+S** 打开收藏与历史。草稿和历史默认关闭，可按连接选择只记摘要或保留正文。关闭记录仍保留已有内容。已有草稿时，重新开启会先询问是否恢复。空白初始页可直接恢复原标签和选中位置，有修改则保留当前编辑、选择和顺序，将尚未打开的原草稿补在末尾。取消会保持暂停。遇到敏感标记或超限提示时，当前修改可能仅在内存中，请在退出前处理。原文有可恢复的副本时会保留上一份。打开收藏或历史只填入标签。模板可用 `{"$param":"城市","type":"text","default":"北京"}` 代替一个完整值，支持 text、integer、number 和 boolean，最多 16 个参数。先预览，修改参数后重新预览，再手动运行。
- **Alt+Q** 打开条件查询或 Solr 参数表单。Solr 原生参数示例为 `{"q":"*:*","fq":[],"rows":20}`。固定结果 A，修改条件执行 B，点“对比”查看同目标的请求、命中精度和本页前 100 条的排名变化。同一文档以实际索引和 ID 或资源与 Schema 主键识别。缺少稳定标识时只比较请求与汇总。
- **Alt+M** 打开服务与资源。ES 和 OpenSearch 按能力显示索引、Mapping、Settings、分片、别名、索引模板和服务端任务。Solr 使用独立的 Schema、主键和提交选项。先核对连接和目标，显式开启写入，再逐项确认。切换连接撤销写入。并发文档冲突时重新读取后再编辑。
- **导入导出**支持 JSON 和 CSV，ES / OpenSearch 另支持 NDJSON。先预览与核对目标，再提交。导出上限 10,000 条，只创建新文件。导入停止时，已经写入的批次和替换模式的清空步骤可能已经生效。检查进度及失败行后再重试。界面显示“已停止”只代表客户端结束。服务端长任务需在任务页另行核对。另有[直连 ES 8.6.1 的独立检查](../../docs/releases/2026-12-24-gpui-rc2.md#直连普通搜索的服务端终态)，仅对应受测的普通搜索。
- **迁移与恢复**只处理手动选择的副本。先核对[文件格式及保护范围](../desktop/README.md)，查看预演的数量和目标，再确认复制。原凭据需要重新输入。当前库没有后续修改时可撤回这次复制。`.sdbpad` 是当前 Windows 账户的回退副本，不含密码和结果，跨机转移需另行处理。

## 构建

从仓库根目录使用 [SearchDBPad.ps1](../../SearchDBPad.ps1)。`npm start` 校验并打开已构建的常规版，缺少程序时先构建。`npm run dev` 增量编译并启动。`npm run build`、`npm run test:native`、`npm run pack`、`npm run dist:portable` 和 `npm run dist:win` 分别对应 `-Action Build`、`Test`、`Pack`、`Portable` 和 `Dist`。原生构建无需 `npm install`，也可直接使用 PowerShell 7 命令。首次联网准备依赖使用 `npm run prepare:native`。后续构建使用锁文件和离线缓存。安装程序需要 NSIS。默认入口校验程序版本、描述、Windows x64 图形标记与散列。实验探针不能作为正式程序启动。

本地有下述隔离工具链时优先使用。其他机器可在已配置 x64 C/C++ 编译器的开发终端运行，Rust 主机目标应为 `x86_64-pc-windows-gnu` 或 `x86_64-pc-windows-msvc`，分别需要 `windres` 或 `rc.exe`。构建脚本不设置系统环境变量。每轮打包在 `release/windows/` 下新建目录，完成后更新 `latest.json`。测试缓存和默认构建分开。

### 对照实验与探针

[GPUI 0.3.0](https://docs.rs/gpui/0.3.0/gpui/) 和 `gpui_platform` 提供窗口、文本渲染、输入事件与虚拟列表。使用 [GPUI Kit](https://github.com/longbridge/gpui-kit) 的 [gpui-component 1.1.0](https://docs.rs/gpui-component/1.1.0/gpui_component/) 及其内置图标。该版本默认后端精确依赖 `gpui = 0.3.0`。启用 `tree-sitter` 提供 JSON 高亮。用 Kit 的 Input / Editor / Root / Theme / Scrollbar，结合 GPUI 的 uniform_list 让表格与按行显示的 JSON 共用结果。Kit 也提供 Table、Tree、Resizable 等，本原型自行处理列顺序、树和分隔比例。Tokio 承载 N2 的异步任务，serde_json 用于 V1 值。新依赖及锁文件仅属于此工作区。

本机使用 [第二阶段项目内工具链](../preview/README.md) 的 Rust 1.100.1 GNU、GNU binutils 和 w64devkit 里的 GCC。脚本期望 `.orca/phase1-rust/rustup`、`.orca/phase2-tauri/cargo`、`.orca/phase2-tauri/w64devkit/bin` 已就绪。单独启动 PowerShell 7 执行，环境变量只影响此进程及子进程。以下命令会更新本轮 GPUI 包，保留前两阶段产物。

```powershell
# 从仓库根目录运行。首次联网加 -Fetch，缓存完整时省略。
pwsh -NoProfile -File native/gpui-preview/windows.ps1 -Fetch -Package
# 可选实验包。需要系统 tar.exe 和锁定的 .crate 缓存。
pwsh -NoProfile -File native/gpui-preview/windows.ps1 -ParallelStartup -Package
```

- [Zed 的 Windows 构建说明](https://zed.dev/docs/development/windows)涵盖整个编辑器，列有 MSVC、SDK、CMake 等。本机常规目录没有找到 VS 或 SDK，PATH 中没有 fxc。直接发布构建停在 `gpui_renderer_d3d11 0.3.0/build.rs` 的 `Failed to find the Windows SDK`。该 crate 支持 `GPUI_FXC_PATH` 或 `GPUI_SHADERS_DIR`。脚本读取锁定 crate 自带 HLSL，通过 [D3DCompile](https://learn.microsoft.com/en-us/windows/win32/api/d3dcompiler/nf-d3dcompiler-d3dcompile) 和系统 D3DCompiler_47.dll 编译 8 组顶点与像素着色器，使用对应入口、vs_4_1 / ps_4_1 和 O3，检查 16 份 DXBC。通过后者传给官方构建脚本。无需替换框架代码或修改系统设置。
- 另有配置好的 Windows MSVC、SDK 和 fxc 环境时，可在本目录直接执行 `cargo build --release --locked`，由上游负责着色器。该路径未在本机验收。
- [windows.ps1](windows.ps1) 运行 fmt、check、test、Clippy 和两次 release 构建。默认构建不包含 `probe.rs` 和 `composition.rs`，ZIP 只允许一个 EXE，回读解压流校验 SHA-256。`--features probe` 仅用于本机自动化，产物位于 `.orca/gpui-rc2/searchdbpad-gpui-probe.exe`，实验版位于其同级的 `parallel/` 目录。测试版会记录合成查询和结果，勿用于真实业务数据。试用包没有该文件指令通道。
- 仅实验版通过 [parallel.ps1](parallel.ps1) 校验原始归档和补丁位置，在项目临时目录把 [parallel.rs](parallel.rs) 加入 Windows 平台实现。只对首次设备初始化启用工作线程，UI 线程同时准备文本服务。若特定驱动或输入法异常，关闭后运行常规包。也可仅对实验进程设置 `SDBP_GP_SERIAL_DEVICE=1` 以跳过这两项改动。不要在测量时设置此项。
- [安装包构建](installer/build.ps1) 使用本地 NSIS 工具，正式包不携带探针、旧版程序、数据或证书。单独的离线验收包附带测试用的上版程序。

## 本轮复测

见[原生验收手册](../../tests/live/README.md)。旧 RC.1 可能覆盖暂停期间的草稿，避免使用。

### 人工中文输入

在电脑前使用 PowerShell 7 运行 `pwsh -NoProfile -File tests/gpui/gp.ps1 -Mode Input`，等窗口底部显示步骤后操作。请仅输入指定样例。空引号中用中文输入法键入 beijing，稍停观察候选窗位置，选“北京”。按一次 Ctrl+Z，确认引号恢复为空后重新组词和选词，最后只按一次 Ctrl+Enter。每一步间隔约一秒。窗口最多等待三分钟。观测脚本只存文本分类和匹配结果，代理仅转发固定测试查询。若编辑器没有收到两次组词标记，即使真实查询命中五条，也会标为不完整。输入法名称、候选窗位置和实体按键依赖本人确认。`-Mode InputCheck` 使用模拟组词，不能替代这项人工验收。

[RC.2 搜狗实测](../../docs/releases/2026-12-24-windows-default.md#搜狗输入法)在常规探针上观察到两次上屏、一次撤销和 5 条预期结果。试用者确认两次候选窗都跟随光标且无遮挡。自动检查未采集到组词标记，保留 `incomplete`。未在无探针版本上复测实体输入法。

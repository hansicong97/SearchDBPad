# SearchDBPad GPUI 只读预览

这是一个独立的 Windows x64 Rust 工作区。它复用 [N2 会话](../transport/README.md) 和 [V1 核心](../README.md)，使用 D3D11 绘制窗口。Electron 主客户端和 Tauri 预览仍各自独立。参见[三端对照](../../docs/releases/2026-12-23-gpui-workbench.md)和[第二轮性能与输入复测](../../docs/releases/2026-12-23-gpui-latency.md)。

## 试用

从仓库根目录的 `release/gpui-cancel/` 双击 `searchdbpad-gpui.exe`，或将同目录的 ZIP 解压到新目录运行。此目录是 `0.5.0-preview.6` 常规包，采用上游 GPUI。子目录 `parallel/` 的同名实验包改变了框架初始化顺序，用于[启动与输入对照](../../docs/releases/2026-12-23-gpui-startup.md)，请分目录解压。前几版仍保留在 `release/gpui-preview/`、`release/gpui-latency/` 和 `release/gpui-startup/`。包未签名，单文件，无需 WebView2、Node、Rust 或额外的着色器文件。需要有可用的 Windows D3D11、DirectWrite 与系统 DLL。本机实际测试为 Windows x64、125% 缩放。尚未验证干净机。

1. 选择引擎。点击左栏引擎名称依次切换 Elasticsearch、OpenSearch 和 Solr。输入地址并连接，Solr 基址包括 `/solr`。HTTP 仅限回环，远程使用受信 HTTPS。可选 Basic。使用测试账号，连接及凭据仅在进程内使用。未迁移、读取或保存旧客户端数据。
2. 选择一个具体索引、Collection 或 Core。点击连接行折叠资源树。按 **Alt+F** 搜索字段路径或类型，点击字段插入光标处。再次选择目标可重读字段。读取失败仍可手写。
3. 在多行 JSON 编辑器输入查询。中文组词时先完成选词，再按 **Ctrl+Enter** 运行。用 **Esc** 或停止按钮取消。请求立即发出并锁定目标。短请求会合并刷新，减少空表闪烁。加载画面用只读副本保留原编辑器的撤销历史。查询结束后可按 **Ctrl+Z** 撤销、**Ctrl+Y** 重做。若在该帧前改动正文，完成时会保留新文本并忽略旧查询结果。下面的例子适用于隔离测试脚本生成的 `orders` 数据。试用包未内置引擎或数据，验收结束时节点已停止。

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

4. 点击一行展开该文档，切换表格和 JSON 复用同一份 V1 规范化响应。**Ctrl+Alt+Home / End** 定位表格首尾。横向滚动查看其他列。最多列出 32 个字段，单元格预览会截短长字符串，详情与 JSON 保留原值。复制 JSON 时内容会进入系统剪贴板。
5. 拖动分隔线，双击复位。点“资源”或“字段”切换侧栏。宽度小于 1040 逻辑像素时字段区使用抽屉。点右上角切换跟随系统、浅色和深色。仅本次会话有效。

ES 和 OpenSearch 使用 Mapping、DSL，Solr 使用 Schema 和原生参数 JSON，例如 `{"q":"*:*","fq":[],"rows":20}`。读操作受 N2 白名单约束，单目标、正文 256 KiB、响应 8 MiB、上限 10,000 条。不提供写入、通用控制台、文件菜单、历史、收藏、导入导出或完整聚合响应。

## 构建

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
- [windows.ps1](windows.ps1) 运行 fmt、check、test、Clippy 和两次 release 构建。默认构建不包含 `probe.rs` 和 `composition.rs`，ZIP 只允许一个 EXE，回读解压流校验 SHA-256。`--features probe` 仅用于本机自动化，产物位于 `.orca/gpui-cancel/searchdbpad-gpui-probe.exe`，实验版位于其同级的 `parallel/` 目录。测试版会记录合成查询和结果，勿用于真实业务数据。试用包没有该文件指令通道。
- 仅实验版通过 [parallel.ps1](parallel.ps1) 校验原始归档和补丁位置，在项目临时目录把 [parallel.rs](parallel.rs) 加入 Windows 平台实现。只对首次设备初始化启用工作线程，UI 线程同时准备文本服务。若特定驱动或输入法异常，关闭后运行常规包。也可仅对实验进程设置 `SDBP_GP_SERIAL_DEVICE=1` 以跳过这两项改动。不要在测量时设置此项。
- [复测脚本](../../tests/gpui/) 与[本轮取消和重跑报告](../../docs/releases/2026-12-23-gpui-cancel.md)列明各项验收边界。更新 GPUI Kit 时需核对 `theme/mono_font.rs` 的默认等宽字体和缺失字体探测名，再验证预热是否仍有收益。

## 本轮复测

构建两个版本后，在仓库根目录运行 `pwsh -NoProfile -File tests/gpui/startup.ps1 -Set Cancellation`。需要本机 Elasticsearch 8.6.1 安装目录与 Node 22，使用独立的回环测试节点。仅复测并行版取消可运行以下命令。

```powershell
pwsh -NoProfile -File tests/gpui/gp.ps1 -Mode Stress -Executable .orca/gpui-cancel/parallel/searchdbpad-gpui-probe.exe
```

每次停止只登记一次。后台任务真正结束后，任务回调和绘制前检查中先到的一方恢复编辑器。连续按停止、立即重跑时，旧回调不能接管新查询。脚本核对客户端断开和界面恢复，不推断服务器任务终止。旧版 `-Set All`、`RegularUI` 和 `Compare` 仍使用上轮路径。

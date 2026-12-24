# SearchDBPad Native Preview · Windows 只读工作台

`0.5.0-preview.2` 使用 Vue 3.5、Tauri 2 和本地 [Rust 只读传输层](../transport/README.md)。Tauri 保留独立试用目录和构建命令。仓库根目录的 [Windows 默认客户端](../../docs/releases/2026-12-24-windows-default.md)使用 GPUI。

## 试用

1. 在 Windows x64 安装 Microsoft Edge WebView2 Evergreen Runtime。解压 `SearchDBPad-Native-Preview-0.5.0-preview.2-x64.zip` 后保留同一目录的 `searchdbpad-native.exe` 和 `WebView2Loader.dll`，直接启动 EXE。本机解包目录为 `release/phase2-preview/native/`。只含应用和加载器，应用未签名，未包含 WebView2 运行时或安装器。
2. 本地静态资源随 EXE 加载。未连接引擎时可编辑查询及使用文件菜单。选择 Elasticsearch、OpenSearch 或 Solr，填写服务地址。HTTP 仅支持回环地址，其他地址须使用 HTTPS 和受信证书。Solr 地址含 `/solr`。可选 Basic，凭据不另存。
3. 在左栏选择一个具体索引、Collection 或 Core。用右栏查找字段名或类型，点击将名称插入当前光标位置。Schema 加载失败仍可手写。Solr 使用原生参数 JSON，支持有序的多条 `fq`。
4. 按 **Ctrl+Enter** 查询，按 **Esc** 或点**停止**取消。表格与 JSON 复用一次规范化 V1 响应，点击行展开返回字段。总数为下界时显示 `≥`。字段缺失、`null`、数组和空字符串分别显示。每页最多显示 100 行、32 个字段，展开行和 JSON 可查全部返回字段。支持调整和收起两侧栏，窄窗口用抽屉显示字段。主题支持浅色、深色、跟随系统。
5. **文件 → 设置**聚焦连接设置。选择**打开查询**可导入一个 UTF-8 JSON 对象文件，最大 256 KiB。原生文件选择和窗口中的文本替换确认均可取消，不触发查询。**文件 → 退出**关闭本次会话。

验证时可在相同的合成订单数据上输入下列查询。使用 [ES 8 对照样例](../probes/es8-readonly/case.json) 时只将 `payload.query` 放入编辑器，切勿把整个信封粘入文本框。

```json
{
  "query": { "term": { "sku": "000777" } },
  "sort": [{ "count": "desc" }],
  "size": 2
}
```

## 隔离与限制

- 独立应用标识 `com.searchdbpad.native.preview`，Windows WebView2 默认目录在 `%LOCALAPPDATA%\com.searchdbpad.native.preview`，窗口使用 InPrivate。无旧版数据导入或自动恢复，连接、查询、主题和布局仅在本次会话生效。系统文件选择器自身可能保留最近访问的路径。
- 仅一个本地窗口。由 [构建清单](src-tauri/build.rs) 注册命令，配合[权限清单](src-tauri/capabilities/workbench.json)逐项授权 `connect`、`resources`、`schema`、`query`、`cancel` 及原生菜单事件的订阅与取消。Rust 处理文件选择，页面不能指定读取路径。禁用下载、外部导航和新窗口。无 shell、通用文件或 HTTP 插件，WebView 只使用本地 IPC。
- 凭据留在 Rust 会话中，重连会立即撤销旧连接，即使重连失败。编辑器保留当前查询，重连后必须重新选择目标并主动运行。取消按连接、资源与序号匹配，等待客户端命令结束后才允许下一次查询。服务端任务终止需另测。
- 页面使用独立的 [主题变量](src/tokens.css)，使用带行号的文本编辑器。尚未接入 Monaco、持久化草稿、查询历史、收藏、导出、写入和管理操作。JSON 视图为规范化查询结果。原始响应、所有聚合数据、通配符多目标等不在本次预览范围内。传输层支持范围和上限见 [N2 说明](../transport/README.md)。
- WebView2 检测失败时显示原生安装提示并退出。加载器 DLL 本身缺失时，Windows 可能在 Rust 入口执行之前阻止启动。应解压完整目录。

## 复现构建

从 `native/preview/` 使用 Node 22.22、npm 10+ 和可用的 Windows x64 Rust 工具链。独立 npm 和 Cargo 锁文件只用于预览。WebView API 用于显式 IPC，Vue 插件与 vue-tsc 用于单文件组件，Rust 的 rfd 提供文件选择和启动失败提示。

```powershell
npm ci --ignore-scripts
npm run build
Set-Location src-tauri
cargo fmt --all -- --check
cargo build --release --locked
cargo check --release --all-targets --locked
cargo test --release --locked
cargo clippy --release --all-targets --locked -- -D warnings
```

本机没有在默认目录找到 Visual Studio 链接器和 Windows SDK，使用 Rust 1.100.1 的 `x86_64-pc-windows-gnu` 工具链。Rust 自带 GNU 链接器可用，但独立编译 Tauri 还需要可用的 GNU `dlltool`、`as` 和 `windres`。本机为此在项目临时目录中解压了 [w64devkit 2.12.1 x64](https://github.com/skeeto/w64devkit/releases/tag/v2.12.1) 并核验归档 SHA-256 `4b83a2d99084cd47a63d7845cfcf6cb21423a2b941ef59f7b17d152d82e3333a`。此临时副本的 `bin/x86_64-w64-mingw32-gcc.exe` 别名已改名，保留 `gcc.exe`，使 Rust 使用其自带链接器。无需改动本机已有编译器。不要混用 LLVM 的 dlltool 产物和 GNU 构建缓存，本机尝试该组合时 Tauri 构建脚本退出码为 `0xc0000005`。

在具备以上本机临时目录时，从仓库根目录执行下列设置，再进入 `native/preview/` 运行上述构建。缓存齐全后 Cargo 命令可附加 `--offline`。

```powershell
$root = (Get-Location).Path
$env:RUSTUP_HOME = "$root\.orca\phase1-rust\rustup"
$gnu = "$env:RUSTUP_HOME\toolchains\stable-x86_64-pc-windows-gnu"
$env:CARGO_HOME = "$root\.orca\phase2-tauri\cargo"
$env:CARGO_TARGET_DIR = "$root\.orca\phase2-tauri\out"
$env:Path = "$gnu\bin;$gnu\lib\rustlib\x86_64-pc-windows-gnu\bin;$root\.orca\phase2-tauri\w64devkit\bin;$env:Path"
Set-Location native/preview
```

默认产物在 `src-tauri/target/release/`，设置 `CARGO_TARGET_DIR` 时改在该目录的 `release/`。本机 GNU 产物需要一并复制 `searchdbpad-native.exe` 和 `WebView2Loader.dll`。不要将旧版配置、测试文件或开发工具打入分发目录。

## 窗口复测

在仓库根目录用 PowerShell 7.4+ 执行。按测试进程 ID 查找原生菜单和文件选择控件，使用临时 WebView2 配置与本机回环调试口读取编辑器内容。样例只含合成查询，不连接服务。脚本退出时关闭测试进程。

```powershell
$exe = '.\release\phase2-preview\native\searchdbpad-native.exe'
pwsh -NoProfile -File .\native\preview\verify-menu.ps1 -Executable $exe
pwsh -NoProfile -File .\native\preview\verify-menu.ps1 -Executable $exe -MissingRuntime
```

第二条命令只为子进程指定一个空的 WebView2 运行时目录，不卸载系统组件。运行 `node tests/native-ui/fixtures.cjs` 另起本机临时 HTTP 模拟服务与生产预览窗口，产物写入 `.orca/live/native-engines-<随机标识>/`。只保留经过检查的 PNG 和 `native-fixtures.json`，不要分发浏览器配置目录。

### 本机结果

Windows x64、WebView2 159.0.4402.72、Node 22.22.0 和 GNU Rust 下完成以下检查。

| 项目 | 结果 |
| --- | --- |
| Vue 与 Rust | vue-tsc、Vite、Cargo 格式、release 构建、check、2 个文件读取测试及 Clippy 严格检查通过 |
| 无服务启动 | 未连接引擎时编辑器可读。设置菜单聚焦地址，文件选择器取消后保留编辑内容，选择合成查询在二次确认后替换文本且不运行，菜单退出成功 |
| 模拟缺少 WebView2 | 子进程指向空运行时目录，出现中文安装提示。关闭提示后退出码为 1。真正未安装运行时的干净机器尚待验证 |
| 模拟 OpenSearch 1.3.0、2.14.0 与 Solr 8.11.2、9.6.1 | 真实窗口验证索引、Core 和 Collection 语义，字段搜索与插入，请求与筛选顺序、命中关系和文档标识，表格与 JSON 切换复用请求，模拟 403 脱敏、Schema 不可用时手写查询、Esc 取消与客户端断开及重跑 |

实服与性能数据另见 [窗口测试说明](../../tests/live/README.md) 和第二阶段报告。以上模拟接口结果只验证客户端行为。

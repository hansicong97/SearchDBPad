# SearchDBPad

[English](README.md)

SearchDBPad 是使用 Rust、GPUI、DirectWrite 和 D3D11 构建的 Windows x64 搜索客户端。产品统一由 [SearchDBPad.ps1](SearchDBPad.ps1) 启动。[Cargo.toml](native/gpui-preview/Cargo.toml) 决定版本，当前为 **1.0.0**。[Tauri 实验](native/preview/README.md) 保留独立工作区。

目标引擎包括 Elasticsearch 6–9、OpenSearch 1/2、Solr 8/9。默认只读，支持匿名或 Basic。远程 Basic 使用 HTTPS。远程 HTTP 只允许匿名且须确认。Solr 地址需包含 /solr。见[兼容范围与历史证据](docs/COMPATIBILITY.md)。

## 快速开始

把整个 ZIP 解压到新目录，运行 searchdbpad-gpui.exe。运行成品无需 Node、Rust 或 WebView2。release/windows/latest.json 指向最近一次本地打包，批次目录内的 SHA256SUMS.txt 提供校验值。本地包未签名。

1. 点新建或按 Ctrl+N，选引擎后测试地址。可保存或临时连接。Ctrl+K 打开连接库。
2. 选择资源后默认浏览 50 条。筛选与排序仅在当前浏览页使用，不记历史。工具栏保留「列」。
3. 进入 DSL 或 Solr 参数页复制已应用请求，按 Ctrl+Enter 执行，Esc 停止。Ctrl+S 管理收藏与可选的连接历史。展开资源查看收藏。
4. Alt+Home 返回首页。Ctrl+W 关闭当前标签。Alt+F 查看资源字段。F1 打开外观与帮助。AI 仅为预留入口。

[正式版 1.0.0](docs/releases/v1.0.0.md) 重启后保留主题、工具栏图标模式、表格行高、字段类型显示和默认每页条数。「恢复默认」会保存全部五项默认值。每页条数仅用于新开的浏览标签。

用户库位于 %LOCALAPPDATA%\SearchDBPad.Native。不会自动扫描旧配置。通过[导入预演](native/desktop/README.md)手动选择 JSON 副本，复用连接、分组、收藏、主题和支持的工作台记录。核对新增项后确认，凭据需重填。旧库保持独立。备份不含密码和结果，本地撤销无法撤销服务端写入。

## 构建与验收

构建需 PowerShell 7、稳定版 Windows x64 Rust、C/C++ 工具链和 Windows SDK。仅安装包需要 NSIS。命令包装和协议检查推荐 Node 22.22+、npm 10+。直接运行 PowerShell 的 Build、Test、Start、Pack、Portable、Dist 操作无需 npm 依赖。

```powershell
npm ci                    # 安装 V1 检查工具，仅 TypeScript
npm run prepare:native    # 首次联网获取锁定的 Rust 依赖
npm run dev               # 增量构建并启动
npm run build             # 构建 Windows 发布程序
npm start                 # 校验构建记录并启动
npm run typecheck         # 校验 V1 样本与反例
npm run test:native       # 测试核心、传输、桌面服务和 GPUI
npm test                  # 运行 V1、Node 和 Rust 检查
npm run pack              # 生成解包程序和 SHA-256
npm run dist:portable     # 构建便携 ZIP
npm run dist:win          # 构建 ZIP 和 NSIS 安装包
```

[GPUI](native/gpui-preview/README.md) · [V8](docs/plans/2026-12-24-v8-native.md) · [Architecture](docs/ARCHITECTURE.md) · [Tests](tests/live/README.md)

MIT

# AGENTS.md

以[英文版](AGENTS.md)为准，两份同步维护。

SearchDBPad 是使用 Rust、GPUI、DirectWrite 和 D3D11 构建的 Windows x64 搜索客户端。产品统一由 [SearchDBPad.ps1](SearchDBPad.ps1) 启动。[Cargo.toml](native/gpui-preview/Cargo.toml) 决定版本，当前为 **0.5.0-rc.2**。[Tauri 实验](native/preview/README.md) 保留独立工作区。

目标引擎包括 Elasticsearch 6–9、OpenSearch 1/2、Solr 8/9。默认只读，支持匿名或 Basic。远程 Basic 使用 HTTPS。远程 HTTP 只允许匿名且须确认。Solr 地址需包含 /solr。见[兼容范围与历史证据](docs/COMPATIBILITY.md)。

## 命令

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

## 协作约定

- 先检查 git status，保留无关改动。阅读 SEARCHDBPad_CLIENT_PLAN.md 和[当前计划](docs/plans/2026-12-24-v8-native.md)。版本任务另读 ai-dev-steps/future-releases/ 中存在的对应计划。编辑前说明文件和行为。
- native/gpui-preview/ 负责 GPUI，native/desktop/ 管理账户状态、凭据、恢复与任务。引擎差异、认证和能力放在 native/transport/，桌面操作显式启用。保持 native/wire/v1/ 和核心同步。避免过早抽象和未经批准的依赖。
- 缺少 engineType 的旧连接默认按 Elasticsearch 处理。对密码、密钥、请求头和服务错误脱敏。保留取消、进度、清理和破坏性操作确认。禁止用个人数据或实服代替夹具。
- 改源码后运行 typecheck、npm test 和 build。改打包时运行 pack。手工检查桌面的加载、空、失败、成功、取消、输入、焦点、主题和确认状态。各目标引擎系列使用夹具，实服与干净机验收单独记录。
- 同步两份 README、版本计划和验收记录。保留历史发行记录。交付说明文件、命令、结果及缺口。

用户库位于 %LOCALAPPDATA%\SearchDBPad.Native。不会自动扫描旧配置。通过[导入预演](native/desktop/README.md)手动选择 JSON 副本，复用连接、分组、收藏、主题和支持的工作台记录。核对新增项后确认，凭据需重填。旧库保持独立。备份不含密码和结果，本地撤销无法撤销服务端写入。

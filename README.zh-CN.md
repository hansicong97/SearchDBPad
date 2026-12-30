# SearchDBPad

[English](README.md)

SearchDBPad 是使用 Rust、GPUI、DirectWrite 和 D3D11 构建的 Windows x64 搜索客户端。产品统一由 [SearchDBPad.ps1](SearchDBPad.ps1) 启动。[Cargo.toml](native/gpui-preview/Cargo.toml) 决定源码版本，当前为 **1.0.2**。[Tauri 实验](native/preview/README.md) 保留独立工作区。

目标引擎包括 Elasticsearch 6–9、OpenSearch 1/2、Solr 8/9。默认只读，支持匿名或 Basic。远程 Basic 使用 HTTPS。远程 HTTP 只允许匿名且须确认。Solr 地址需包含 /solr。见[兼容范围与历史证据](docs/COMPATIBILITY.md)。

## 快速开始

把整个 ZIP 解压到新目录，运行 searchdbpad-gpui.exe。运行成品无需 Node、Rust 或 WebView2。release/windows/latest.json 指向最近一次本地打包，批次目录内的 SHA256SUMS.txt 提供校验值。本地包未签名。

1. 点新建或按 Ctrl+N，选引擎后测试地址。可保存或临时连接。Ctrl+K 打开连接库。
2. 选择资源后默认浏览 50 条。筛选与排序仅在当前浏览页使用，不记历史。工具栏保留「列」。
3. 进入 DSL 或 Solr 参数页复制已应用请求，按 Ctrl+Enter 执行，Esc 停止。Ctrl+S 管理收藏与可选的连接历史。展开资源查看收藏。
4. Alt+Home 返回首页。Ctrl+W 关闭当前标签。Alt+F 查看资源字段。F1 打开外观与帮助。AI 仅为预留入口。

[正式版 1.0.0](docs/releases/v1.0.0.md) 重启后保留主题、工具栏图标模式、表格行高、字段类型显示和默认每页条数。「恢复默认」会保存全部五项默认值。每页条数仅用于新开的浏览标签。

用户库位于 %LOCALAPPDATA%\SearchDBPad.Native。不会自动扫描旧配置。通过[导入预演](native/desktop/README.md)手动选择 JSON 副本，复用连接、分组、收藏、主题和支持的工作台记录。核对新增项后确认，凭据需重填。旧库保持独立。备份不含密码和结果，本地撤销无法撤销服务端写入。

## 1.0.2 更新

[下载 Windows x64](https://github.com/hansicong97/SearchDBPad/releases/tag/v1.0.2) · [发布说明](docs/releases/v1.0.2.md) · [查询与恢复计划](docs/plans/v1.0.2-query-recovery.md) · [验证记录与范围](docs/plans/v1.0.2-verification.md)

- 打开索引或集合直接看表格，点「筛选」再编辑。收起后保留输入，表格和已应用条件不变。最多四行条件逐行选「且」「或」，先算「且」，应用前可看带括号的摘要。
- 以合成订单为例，选字段 `status`，输入 `failed` 并应用。点订单编号，在记录详情中找 `reason`。遇到嵌套字段可以切换到原始 JSON。
- 「重试」重复本次请求，「应用」查询正在编辑的条件。修改后查询失败，还可按上次成功条件重查。每次都会重新读取服务。部分返回只供查看。
- 在「设置 → 数据浏览 → Solr 匹配总数」为新开的 Solr 9 浏览标签选择计数方式。默认跟随服务端。优先精确可能更慢，允许近似可设阈值，实际结果仍可能精确。Solr 8 和独立查询沿用原行为。

## 1.0.1 更新

[下载 Windows x64 版](https://github.com/hansicong97/SearchDBPad/releases/tag/v1.0.1) · [发布说明](docs/releases/v1.0.1.md) · [稳定性计划](docs/plans/v1.0.1-stability.md) · [验证记录与范围](docs/plans/v1.0.1-verification.md)

- 新建时可分填协议、主机和端口，或把完整地址粘贴到主机框。「保存并连接」旁的箭头展开「仅保存」。取消新建或仅保存后回到原标签。浏览前可在工具栏核对主机和端口。右键连接可设置、导入导出或关闭。
- 打开资源后先看表格。同一连接有查询在运行时，新浏览页会等它结束，再按你设置的每页条数加载。高级查询仍需手动运行。
- Elasticsearch 和 OpenSearch 可按名称或类型查找字段。手输值后直接按 Enter 会按原文提交，保留大小写。要用建议值，请点选或用方向键选中后按 Enter。要保留原条件，先点「添加条件」，再从右侧选字段。Solr 沿用 q 和 fq。
- 单击表头，或用 Tab 聚焦表头后按 Enter 或空格，轮换升序、降序和取消排序。菜单键可打开排序选项。浏览页按已应用条件重新查询，独立查询页仅排序本页。浏览表格空闲时按 Esc，仍可用方向键移动、用 F2 编辑。
- 单击数据格选中它，点行首小格或行尾空白选中整行。Ctrl+C 复制所选内容。「记录详情」和下方的「单元格编辑器」可以分别开关。选中单格后按 Enter 查看，F2 编辑可用字段，编辑时 Ctrl+S 保存到当前标签的内存草稿。关闭标签或重连时，取消丢弃可保留草稿。草稿不写回服务器。
- 在空库中导入 .sdbpad 会预览外观变化，确认后可立即撤销。旧备份缺少的显示偏好沿用本机值，合并到非空库保留本机外观。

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

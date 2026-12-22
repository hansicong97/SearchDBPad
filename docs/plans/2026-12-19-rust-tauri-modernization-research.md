# SearchDBPad Rust、Tauri 与产品升级研究方案

- 日期：2026-12-19
- 状态：研究与方案提案，未批准为实施计划
- 代码基线：仓库当前 `0.4.1`
- 研究范围：同类产品、桌面技术路线、UI 设计语言、AI 能力边界和迁移策略

本文用于回答一个问题。SearchDBPad 是否应当因为 Rust、Tauri 2 和 AI 原生桌面应用成为趋势而整体重构，以及重构应该怎样降低风险地落地。

本文不是把候选技术当作已经决定的实现，也不替代后续版本计划。真正进入开发前，需要先确认目标用户、首个新架构版本的范围和是否接受并行维护旧版 Electron。

## 1. 结论摘要

### 1.1 应该升级，但不建议一次性推倒重来

SearchDBPad 当前已经具备可复用的产品核心。它有三层安全边界、typed preload、引擎中立 adapter、Elasticsearch/OpenSearch/Solr 能力模型、任务进度与取消、导入导出和独立的兼容性测试。把这些全部丢掉再重写，会把已经解决的协议兼容和数据安全问题重新引入。

建议采用“稳定版保留、核心先迁移、界面再换代”的渐进式重构。

长期目标可以确定为：

```text
Tauri 2 + Rust core + Vue 3 + TypeScript
```

但是目标架构和第一步实施不应混为一谈。第一阶段先把 Rust core 做成可测试的独立领域核心，再接入 Tauri。旧 Electron 版本继续作为可发布基线和行为参照。Vue 3 的新界面消费稳定的跨边界契约，不在 Vue 迁移阶段重新设计搜索引擎业务规则。

### 1.2 产品定位不应扩大为“所有数据库客户端”

DBX 的多数据库、插件、MCP 和 CLI 组合值得研究，但 SearchDBPad 没有必要复制 DBX 的 70 多种数据源范围。SearchDBPad 更适合形成明确的搜索数据工作台定位。

建议定位为：

> 面向开发、测试、搜索研发和运维人员的本地优先搜索引擎工作台，重点解决连接安全、文档查询与编辑、查询调试、跨环境对比和可靠的数据搬运。

这条路线避开了 Kibana 或 OpenSearch Dashboards 的完整观测平台竞争，也避免在资源有限时进入通用数据库客户端的连接数量竞争。

### 1.3 AI 应该成为受控的工作流入口

AI 的第一批价值应当是理解 Schema、生成和解释查询、诊断错误、比较环境和辅助导入映射。AI 不应默认拥有写入权限，也不应绕过当前的 capability、确认和取消机制。

推荐把 AI 做成受策略控制的本地能力和可选 MCP 服务，而不是在 renderer 中放置一个可以直接访问所有连接的聊天框。

## 2. 当前项目基线

以下结论来自当前 checkout、`package.json`、README、架构文档和源码统计。

| 项目 | 当前状态 |
|---|---|
| 桌面壳 | Electron 32，electron-builder 25 |
| 前端 | React 18、TypeScript 5、Vite 5、Ant Design 5、Zustand |
| 主进程 | 网络、文件、持久化、任务和 IPC handler 集中在 `src/main/` |
| 边界 | `contextIsolation: true`，`nodeIntegration: false`，renderer 通过 `window.searchApi` 调用主进程 |
| 引擎 | Elasticsearch 6.x–9.x、OpenSearch 1.x/2.x、Solr 8/9 的 adapter 基线 |
| 当前版本 | `0.4.1`，已包含紧凑布局和外观设置 |
| 代码规模 | `src/main` 约 6,214 行，`src/renderer` 约 11,495 行，`src/shared` 约 1,043 行，`src/preload` 约 503 行 |
| 当前 portable 产物 | 本地 `SearchDBPad-0.4.1-portable.exe` 约 92.02 MB |
| 已有产品能力 | 连接管理、资源浏览、查询、文档 CRUD、导入导出、进度、取消、收藏、模板、主题切换 |
| 仍需独立验收 | 真实服务器矩阵、完整 Electron UI 状态、Windows 安装和升级、代理/TLS、大文件任务 |

当前架构已经有很好的迁移起点。`src/shared/ipc.ts` 和 `src/main/search/adapter.types.ts` 可以作为未来 Rust 命令和前端类型的契约来源。现有 `engineType` 兼容规则、能力检查、请求序号和安全错误映射必须在重构中保留。

当前界面的主要问题不是“React 不能做桌面端”，而是界面仍然接近管理后台拼装方式。典型特征包括固定的连接侧栏、Card 套 Card 的内容组织、按钮和状态分散在不同面板、查询上下文缺少全局恢复、设计 token 还没有成为独立的产品语言。它可以继续承载业务，但不适合作为长期工作台的最终形态。

## 3. 市场产品观察

本节依据 2026-12-19 公开资料整理，未对每个产品逐项安装实测。产品功能会持续变化，正式排期前需要重新核对版本。

| 产品 | 已公开的核心方向 | 对 SearchDBPad 的启发 |
|---|---|---|
| Elasticvue | 提供桌面、浏览器扩展、Web 和自托管形态，覆盖集群、索引、分片、文档、搜索和 REST | 多形态交付可以扩大可用场景，但核心仍是高频数据操作和清晰导航 |
| Dejavu | 面向 Elasticsearch/OpenSearch 的浏览和编辑，强调筛选、表格、查询视图以及导入导出 | 结果表格、筛选和导入导出是搜索数据工具的核心体验，不应只做 API 包装 |
| Kibana / OpenSearch Dashboards | 官方或生态完整工作台，包含 Dev Tools、可视化、监控、安全、告警和管理插件 | 不与它们竞争完整观测平台，专注本地、轻量和数据操作闭环 |
| Elastron | Elasticsearch 桌面客户端，提供集群监控、索引、搜索、Profile、API Playground 和 AI 助手 | 搜索调试和 AI 解释可以成为垂直特色，但必须按能力和权限显示 |
| DataGrip | 支持 50 多种数据库，提供 Schema 感知补全、数据编辑、历史恢复、AI agent、MCP 和操作确认 | 查询上下文、对象引用、历史、权限和人工确认比单独的聊天窗口更重要 |
| DBeaver | 依靠 JDBC 和插件扩展覆盖大量数据源，拥有数据编辑、任务、迁移、AI、MCP、云连接和安全能力 | 可以借鉴连接组织、任务中心、数据传输和扩展边界，不能照搬 Java/JDBC 依赖 |
| TablePlus | 强调现代、原生、清晰的数据库工作区，同时保持多数据源、表格编辑和本地数据处理 | 视觉克制、低干扰、多标签和快速操作值得借鉴 |
| DBX | Tauri 2、Rust、Vue 3，覆盖多类数据库，提供插件、MCP、CLI 和桌面/Web 复用 | 借鉴分层、插件隔离和 AI 接入方式，保留 SearchDBPad 的搜索引擎聚焦 |

可以归纳出四个市场共识：

1. 用户需要的是完整任务闭环，包括连接、发现、查询、编辑、导出和恢复。
2. 大量连接并不能替代清晰的目标环境标识和安全确认。
3. AI 入口必须知道 Schema 和当前对象，并且展示即将执行的操作。
4. 任务历史、查询历史和数据传输可靠性已经成为桌面客户端的基础能力。

参考资料： [Elasticvue](https://elasticvue.com/)、[Dejavu](https://github.com/appbaseio/dejavu)、[OpenSearch Dashboards](https://opensearch.org/platform/opensearch-dashboards/)、[Elastron](https://elastron.eney.solutions/)、[DataGrip 功能概览](https://lp.jetbrains.com/datagrip/features-overview/)、[DBeaver Community](https://dbeaver.io/)、[TablePlus 文档](https://tableplus.com/docs/overview)、[DBX GitHub](https://github.com/JcEvoX/DBX)。

## 4. Rust、Tauri 2 与当前 Electron 的判断

### 4.1 Tauri 2 的真实优势

Tauri 官方架构使用系统 WebView 渲染前端，把 Rust 代码编译进应用，不捆绑完整 Chromium 运行时。官方文档也明确说明了 WebView、Rust API 和 JavaScript API 之间通过消息传递连接。对 SearchDBPad 来说，实际收益包括：

- 安装包和空闲运行负担有机会下降。当前 0.4.1 portable 产物约 92 MB，这个指标值得通过新旧版本实测，而不是直接承诺固定压缩比例。
- 文件、网络、任务和凭据逻辑可以从 Node 主进程迁移到 Rust，减少动态脚本权限和运行时依赖。
- Tokio、`reqwest`、`serde`、流式 IO 和取消 token 适合长查询、导入导出和并发任务。
- Tauri 的 capability、permission 和 scope 模型可以把文件、shell、网络等权限写成明确配置。
- Rust core 可以同时服务桌面、CLI、MCP server 和未来的 Web backend，减少业务规则复制。

### 4.2 迁移成本和不应忽略的限制

- Tauri 依赖 Windows WebView2。Windows 10 1803 及以后通常已经有 WebView2，但安装环境、企业策略和离线机器仍需验证。
- Tauri Windows 开发需要 Microsoft C++ Build Tools 和 Rust MSVC 工具链，CI 和新贡献者环境会比当前 Node-only 项目复杂。
- 系统 WebView 让不同平台的渲染行为存在差异，Monaco、文件拖放、快捷键、窗口菜单和打印等功能需要重新验收。
- Rust 的所有权、异步生命周期、错误类型和编译时间会提高业务迁移成本。现有 TypeScript adapter 不能机械翻译为 Rust。
- Tauri 的权限模型只有在命令、scope 和前端入口同时收紧时才有效。官方文档明确要求通过 capability 授予或拒绝命令权限。
- Electron 现在的安全边界已经可以满足本项目。Electron 官方仍建议开启 context isolation、关闭 Node integration 并启用 sandbox，因此“换 Rust 等于修复安全问题”是不准确的。

因此，Tauri 的主要理由应当是更小的运行时、Rust core 的任务可靠性、跨端复用和更清晰的权限配置。它不是用来掩盖产品模型、验收不足或 UI 设计问题的捷径。

### 4.3 对 Rattle 和 Rue 的判断

Rattle 官方仓库把自己标为 research preview、未经过安全审计，也不建议用于部署。Rue 官方仓库则明确说明仍处于早期阶段，语法、语义、运行时和标准库都在变化。这两类项目很适合观察 AI 辅助编程和可验证系统软件的发展，但不适合作为 SearchDBPad 的生产实现语言。

在当前阶段，Rust 仍然比这些实验性语言拥有更完整的桌面、网络、异步、跨平台和发布生态。SearchDBPad 应该吸收“契约、验证、权限和可审计”的思想，而不是追逐实验语言本身。

参考资料： [Tauri 架构](https://v2.tauri.app/concept/architecture/)、[Tauri 安全模型](https://v2.tauri.app/security/)、[Tauri 权限](https://v2.tauri.app/security/permissions/)、[Tauri Windows 前置条件](https://v2.tauri.app/start/prerequisites/)、[Electron 安全建议](https://www.electronjs.org/docs/latest/tutorial/security/)、[Rattle 官方仓库](https://github.com/anthropics/rattle)、[Rue 官方仓库](https://github.com/rue-language/rue)。

### 4.4 三条技术路线比较

| 路线 | 迁移风险 | 可以得到的收益 | 主要缺点 | 判断 |
|---|---|---|---|---|
| 继续 Electron + React | 低 | 交付连续，现有生态和测试都能复用 | 运行时和主进程仍然较重，不能验证 Rust core | 适合作为稳定版，不适合作为长期升级终点 |
| Tauri 2 + React + Rust | 中 | 先得到 Rust core、Tauri 权限和较轻壳体，前端迁移较小 | 未来若换 Vue，会有两次前端边界适配 | 适合作为技术验证和过渡版本 |
| Tauri 2 + Vue 3 + Rust | 高 | 一次建立目标壳体和新的工作台设计语言 | 前端和后端同时变化，回归面最大 | 适合作为目标架构，必须建立在前两步契约稳定之后 |

推荐采用第二条路线验证基础设施，再以第四阶段完成第三条路线。这样可以避免为了验证 Tauri 而先重写所有页面，也不会把 Vue 迁移永久拖成没有明确终点的过渡。

## 5. 推荐的目标架构

### 5.1 分层结构

```text
Vue 3 + TypeScript workbench
        |
Tauri commands / events, generated types
        |
Rust application core
  domain / capabilities / services / jobs / storage
        |
Rust engine adapters
  Elasticsearch / OpenSearch / Solr
        |
HTTP, TLS, proxy, file streams, OS credential store
```

建议的仓库结构如下。具体 crate 名称可以在实施计划中确认。

```text
apps/desktop/                 Vue 3 renderer and Tauri shell
crates/searchdb-domain/       engine-neutral models and versioned contracts
crates/searchdb-adapters/     ES, OpenSearch and Solr adapters
crates/searchdb-services/     connection, resource, query, document, transfer
crates/searchdb-storage/      SQLite metadata and OS secret references
crates/searchdb-jobs/         progress, cancellation, resume and task history
crates/searchdb-ai/           guarded AI tools and MCP facade
tests/fixtures/               protocol fixtures shared by Rust and UI checks
```

### 5.2 迁移时必须保留的契约

1. `SearchEngineManifest` 和 capability 模型继续作为引擎边界。新增能力使用可选 capability，不把 Solr 或 OpenSearch 特有能力强塞进通用接口。
2. 连接缺少 `engineType` 时继续按 Elasticsearch 读取。迁移必须带版本号、备份和失败回退。
3. renderer 不能直接访问搜索服务、文件系统、shell 或凭据。所有操作经过 Tauri command，并在 Rust 侧做 runtime validation。
4. 每个命令都要有 request id、连接和资源上下文、取消语义、稳定错误码以及不含秘密的用户消息。
5. 长任务使用 Tokio cancellation token 和事件流。成功、失败、取消、窗口关闭和重启恢复都要有明确终态。
6. 现有 adapter fixture、真实服务器矩阵和 Electron UI 证据分开保留。Rust 测试通过不等于真实服务器或桌面 UI 已验收。

### 5.3 存储和凭据

连接元数据、查询历史、草稿、任务记录和用户设置建议从无界的配置对象中分离出来，逐步迁移到 SQLite。密码、API key 和认证 header 只保存系统凭据引用，不进入查询历史、日志、诊断包或错误文本。

便携版需要单独定义凭据行为。无法使用系统凭据库时，应明确提示用户选择临时会话、受保护的本地存储或不保存，而不是静默降级到明文。

## 6. UI 和设计语言升级

### 6.1 工作台结构

建议把当前“连接侧栏 + 单一详情卡片”升级为搜索工作台：

```text
┌────────────────────────────────────────────────────────────┐
│ 全局命令栏  当前环境  连接状态  任务  设置                  │
├──────────────┬───────────────────────────────┬─────────────┤
│ 连接与资源树  │ 查询标签 / 文档结果 / 对比工作区 │ Schema 检查器 │
│ 收藏和历史    │ 编辑器、过滤器、结果表格         │ 字段和能力    │
├──────────────┴───────────────────────────────┴─────────────┤
│ 任务中心、请求日志摘要、取消和失败重试                     │
└────────────────────────────────────────────────────────────┘
```

首期不需要同时实现所有区域。优先顺序应是连接与资源树、查询标签、结果表格、任务中心和清楚的环境标识。

### 6.2 视觉原则

- 以工作台中性底色和明确层级取代多层 Card。
- 使用设计 token 统一背景、边框、文本、强调色、危险色和引擎标识色。
- 生产连接、只读连接和本地连接用稳定的环境色和文字标签共同表达，不能只靠颜色。
- 查询编辑器、结果表格和 JSON 视图使用等宽字体和一致的间距规则。
- 把刷新、执行、停止、复制、导出、删除等操作放在稳定位置，并为高频动作提供键盘快捷键。
- 窄窗口时优先收起次要面板，不让表格和编辑器出现横向挤压后的不可读状态。
- 保留浅色、深色和系统主题，但重新定义 token。主题不应只是把 Ant Design 默认颜色整体反转。

### 6.3 工作流优先的交互

- `Ctrl/Cmd + K` 打开命令面板，统一连接、资源、查询、收藏、设置和任务动作。
- 查询历史按连接、资源、查询语言和时间筛选，恢复时先显示目标并由用户主动执行。
- 结果表格提供列配置、JSON 视图和原始响应视图，三者复用同一执行结果。
- 破坏性操作显示目标环境、资源、影响范围和请求摘要，写入操作默认需要确认。
- 任务中心显示进度、吞吐、失败行、取消和重试，不把长任务藏在 toast 中。

## 7. AI 原生能力边界

### 7.1 适合首批落地的能力

1. 从当前 Schema 生成 DSL、Solr 参数或过滤条件。
2. 解释查询、Mapping、Settings、错误和 Profile 结果。
3. 根据自然语言生成只读查询，并在执行前展示请求预览。
4. 选择两个环境，对比 Mapping、Settings、alias 和指定文档。
5. 生成导入字段映射和冲突处理建议，先做 dry-run。
6. 将查询、Schema 摘要和错误摘要交给外部 agent，通过 MCP 暴露最小工具集。

### 7.2 必须有的安全约束

- 每个连接设置 AI 允许的工具集合和只读/可写模式。
- 读取文档前支持字段白名单和敏感字段遮蔽。
- 写入、删除、批量导入、reindex 和 maintenance 操作必须二次确认。
- AI 生成的请求展示目标连接、资源、语言、正文和预计影响范围。
- 记录 agent 操作摘要和用户批准结果，但不保存密码、完整 Authorization header 或未经用户允许的业务响应。
- MCP server 独立于 UI，使用显式连接 allowlist，默认不暴露全部连接。
- 模型供应商、API key、代理和是否允许云端传输由用户明确配置。默认不上传查询正文和文档内容。

AI 的产品价值来自“有上下文并且可复核”，不来自一个无边界的聊天窗口。

## 8. 分阶段迁移路线

下面的阶段是建议顺序，不是已批准的版本号或工期。

### 阶段 0：决策和基准

目标是先量化迁移收益并确定产品边界。

- 记录当前启动时间、空闲内存、连接列表加载、查询响应、100 MB 导入和取消延迟。
- 记录 0.4.1 portable、安装包、启动日志和 Electron UI 验收结果。
- 选择三条主流程作为新旧版本的行为基准。连接与探测、查询与结果、导入导出与取消。
- 确认目标用户和最高频任务，暂不扩展到通用数据库。

退出条件是有可复测的基准和明确的首期新架构范围。

### 阶段 1：领域契约和存储先行

目标是让 Rust 迁移不依赖 UI 重写。

- 把 adapter manifest、capability、request/result、error code、job state 变成版本化模型。
- 设计 TypeScript 类型生成或共享 schema，避免手写三份 command 类型。
- 设计连接、收藏、历史、草稿、任务和凭据引用的迁移格式。
- 先完成 secret redaction、路径校验、资源名校验和旧连接兼容测试。

退出条件是 Rust core 可以在无界面环境读取 fixture、验证请求并返回稳定结果。

### 阶段 2：Rust core 和适配器

目标是迁移最容易独立验收的后端能力。

建议顺序是：

1. HTTP、TLS、代理和错误映射
2. 版本探测和 capability
3. 连接与资源列表
4. Schema、查询和文档 CRUD
5. 流式导入导出、取消、临时文件和任务历史
6. 引擎特有操作和维护能力

每一步都保留 TypeScript 版本作为行为参考，使用同一批 fixtures 和真实服务器验收脚本比较结果。

### 阶段 3：Tauri 2 壳和双运行路径

目标是先验证打包、权限和窗口生命周期。

- 新建独立 Tauri workspace，不修改现有 Electron 入口。
- 第一轮可以让现有 React bundle 通过兼容 bridge 调用 Rust core，用来证明 WebView2、菜单、文件选择、更新和打包流程。
- 兼容 bridge 只作为迁移工具，不能成为永久的双重 IPC 层。
- 为 Tauri commands 建立 capability 文件和最小 scope，逐个增加文件、网络和更新权限。

退出条件是新壳能完成连接、只读查询、导出和取消，且旧版发布流程仍然可用。

### 阶段 4：Vue 3 工作台和设计系统

目标是解决当前 UI 的结构和设计语言问题。

- 用 Vue 3、TypeScript、Vite 和经过筛选的组件基础重建工作台。
- 先实现连接导航、查询标签、结果表格、Schema 检查器和任务中心。
- 设计 token、主题、状态、表格、编辑器、确认弹窗和错误提示作为共享标准。
- 页面逐个消费稳定的 Rust command contract，不重新实现 adapter 规则。

退出条件是三条主流程在新界面完成，并通过 loading、empty、error、success、cancel 和 destructive confirmation 验收。

### 阶段 5：AI、MCP 和扩展边界

目标是把 AI 能力接入既有安全边界。

- 先做只读 Schema 问答、查询生成和错误解释。
- 再做受控的写操作预览和用户确认。
- 最后提供独立 MCP server、CLI 和可选插件协议。
- 插件协议需要版本协商、manifest、签名、权限、隔离进程、卸载和回滚，不以 renderer 动态 import 代替安全模型。

退出条件是 AI 操作可以追溯、可拒绝、可取消，且不会泄露连接秘密。

### 阶段 6：发布替换和跨平台

目标是让新版本成为可维护的主线。

- 完成 Windows x64 安装、portable、升级、卸载和凭据迁移。
- 完成 macOS 和 Linux 的窗口、文件、凭据、代理、证书和打包差异验收。
- 新旧版本并行一段时间，提供导出和回退路径。
- 达到真实服务器、Electron/Tauri UI 和发布产物的独立验收门槛后，再停止 Electron 主线。

## 9. 关键风险和决策门

| 决策 | 建议 | 暂不接受的做法 |
|---|---|---|
| 是否全量重写 | 接受分阶段迁移，保留旧版参照 | 一次性删除现有 adapter、fixture 和持久化格式 |
| 前端框架 | 新工作台采用 Vue 3，旧 React 作为过渡参考 | 在 Rust 迁移同时重写所有业务规则和所有页面 |
| IPC | 版本化 Tauri command 和事件，生成前端类型 | 由 renderer 自己拼接 URL 或复制隐式类型 |
| 存储 | SQLite 管理元数据，系统凭据库存秘密 | 把密码放回普通 JSON 或查询历史 |
| AI | 只读优先，工具 allowlist，写入前确认 | 一个默认拥有所有连接写权限的聊天代理 |
| 插件 | 稳定 adapter 后再做签名和隔离协议 | 用动态导入或未审查脚本实现插件市场 |
| 性能 | 以当前 0.4.1 基准对比 | 只用“Rust 更快”或“体积更小”作为验收 |
| 兼容性 | 继续以真实服务器矩阵为发布门槛 | 把 fixture 或编译通过描述成服务器兼容 |

## 10. 建议的首个批准范围

如果现在需要确定一个可以进入详细设计的范围，建议只批准下面这组内容：

1. 新建 Rust core crate，覆盖连接探测、资源列表、只读查询和错误映射。
2. 定义版本化 command contract 和前端类型生成方式。
3. 设计凭据引用、连接迁移和查询历史的数据格式。
4. 新建 Tauri 2 最小壳，验证 WebView2、菜单、文件选择、权限和 Windows portable。
5. 输出 Vue 3 工作台的结构稿和设计 token 规范，不在这一阶段重写所有页面。
6. 以当前 0.4.1 通过的 fixture、测试和真实服务器脚本作为新旧实现的共同验收基线。

这个范围能够验证 Rust/Tauri 是否真的改善产品，而不会在没有用户验证的情况下同时承担后端重构、前端重写、AI 接入和多平台发布四类风险。

## 11. 验收证据要求

未来每个阶段都要分开记录以下证据：

| 层次 | 证据 |
|---|---|
| 协议和模型 | Rust 单元测试、共享 schema、错误码和迁移测试 |
| 引擎 | ES 6.x–9.x、OpenSearch 1.x/2.x、Solr 8/9 的真实服务器记录 |
| UI | loading、empty、error、success、cancel、快速切换和破坏性确认 |
| 任务 | 大文件、网络中断、取消、失败行、恢复和重启后的终态 |
| 安全 | command 权限、CSP、秘密脱敏、凭据引用、路径 fuzz 和 AI allowlist |
| 发布 | Windows installer、portable、升级、卸载、回滚和产物摘要 |
| 性能 | 启动、空闲内存、查询、导入导出、取消延迟和包体积的前后对比 |

任何一类没有执行，都应明确写成待验收，不能用另一类证据代替。

## 12. 本轮本地核验

本轮没有修改业务源码，只新增本提案文档。使用本机已有 Node 24.22.3 运行时绕过了 `mise` 的版本安装问题，结果如下：

- TypeScript renderer 和 main 两套 typecheck 通过。
- Vitest 26 个测试文件、264 个测试通过。
- Vite production build 通过。
- 构建仍提示主 renderer chunk 约 4.62 MB，说明后续 UI 重构应把 Monaco、Ant Design 和引擎专用面板纳入拆包与启动性能基准。
- 未运行 `npm run pack`，也未进行真实服务器或 Electron 手工界面验收。

第一次直接执行 `npm run typecheck` 时，`mise` 尝试联网安装 Node 24.12.0，并因当前环境无法访问远程版本源和用户级安装目录而失败。这是工具链环境限制，不是项目检查结果。

## 13. 研究资料

- [Tauri Architecture](https://v2.tauri.app/concept/architecture/)
- [Tauri Security](https://v2.tauri.app/security/)
- [Tauri Permissions](https://v2.tauri.app/security/permissions/)
- [Tauri Prerequisites](https://v2.tauri.app/start/prerequisites/)
- [Electron Security](https://www.electronjs.org/docs/latest/tutorial/security/)
- [Elasticvue](https://elasticvue.com/)
- [Dejavu](https://github.com/appbaseio/dejavu)
- [OpenSearch Dashboards](https://opensearch.org/platform/opensearch-dashboards/)
- [Elastron](https://elastron.eney.solutions/)
- [DataGrip Features](https://lp.jetbrains.com/datagrip/features-overview/)
- [DBeaver Community](https://dbeaver.io/)
- [TablePlus Overview](https://tableplus.com/docs/overview)
- [DBX repository](https://github.com/JcEvoX/DBX)
- [DBX 技术路线访谈](https://developer.cloud.tencent.com/article/2725786?policyId=1003)
- [Rattle repository](https://github.com/anthropics/rattle)
- [Rue repository](https://github.com/rue-language/rue)


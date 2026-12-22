# SearchDBPad 搜索工作台升级记录

- 日期：2026-12-19
- 类型：开发阶段升级记录，未对应新的发布版本
- 基线：`0.4.1`

## 已完成

- 连接侧栏和工作区升级为更现代的工作台布局，补充环境状态、健康状态、空状态、状态栏、响应式规则和浅色/深色设计 token。
- 保留现有 Electron、React、Ant Design 和 typed `window.searchApi` 边界，没有改动搜索引擎 adapter 的 HTTP 规则。
- 新增按连接、资源和查询语言保存的查询草稿。
- 新增脱敏查询历史，支持删除、清空、按上下文过滤和恢复到编辑器。恢复不会自动执行查询。
- 查询历史记录成功、失败、取消和进程重启中断状态。历史写入失败不会覆盖服务器查询结果。
- 新增 `native/` Rust domain foundation，覆盖引擎类型、legacy Elasticsearch fallback、capability manifest、request context、job 状态和安全错误文本。
- 安装并采用 `frontend-design` 与 `web-design-guidelines` skill 作为本轮 UI 设计和可访问性检查依据。

## 验证

- 两套 TypeScript typecheck 通过。
- Vitest 27 个测试文件、270 个测试通过。
- Vite production build 通过。
- `electron-builder --dir` 在允许访问 Electron 镜像后通过，产物为 `release/win-unpacked/SearchDBPad.exe`。
- Electron 手工窗口检查在当前受管环境中被 GPU sandbox 启动限制阻断，未把该场景记录为通过。
- Rust/Cargo 当前环境不可用，因此 `native/` 仅完成源码审阅，Rust 编译和测试仍待安装 Rust MSVC 工具链后执行。

## 后续

- 安装 Rust MSVC 工具链后运行 `cargo fmt --manifest-path native/Cargo.toml --all -- --check`、`cargo check --manifest-path native/Cargo.toml --workspace` 和 `cargo test --manifest-path native/Cargo.toml --workspace`。
- 在真实 Elasticsearch、OpenSearch 和 Solr 环境验证查询历史、草稿恢复、取消和权限错误。
- 继续按分阶段路线把 Rust core 接入 Tauri 2，暂不删除 Electron 稳定路径。

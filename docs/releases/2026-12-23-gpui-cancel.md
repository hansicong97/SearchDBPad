# SearchDBPad · GPUI 停止与重跑

2026-12-23，Windows x64 本地只读预览 `0.5.0-preview.6`。沿用[上一轮](2026-12-23-gpui-startup.md)的启动实验与测试终点。**建议保留此次取消修复，继续独立预览。** 并行版三批压力测试均达到 20 ms 的 P95 目标，仍有 6 次超过 20 ms。启动需要实验性框架补丁，首次打开与真实中文输入法仍有验收缺口。Electron 继续作为默认客户端。

## 交付

- 试用推荐[常规包](../../release/gpui-cancel/SearchDBPad-GPUI-0.5.0-preview.6-x64.zip)，ZIP 19.89 MiB，单文件 48.82 MiB。另有[并行实验包](../../release/gpui-cancel/parallel/SearchDBPad-GPUI-0.5.0-preview.6-x64.zip)，ZIP 19.99 MiB，单文件 49.09 MiB。请分目录解压。均未签名，无 WebView，使用 Windows D3D11、DXGI、DirectWrite 和系统 TLS。详见[试用步骤](../../native/gpui-preview/README.md)。
- [离线交互报告](../../release/gpui-cancel/evidence/index.html)支持按停止时机、批次和是否超过目标筛选，查看每次请求的耗时及截图。[汇总](../../release/gpui-cancel/evidence/summary.json)、[原始记录](../../release/gpui-cancel/evidence/raw/)、[打包版模拟测试](../../release/gpui-cancel/evidence/package/)、[检查日志](../../release/gpui-cancel/evidence/checks/)与两个 ZIP 均为本机产物，Git 忽略 `release/` 及 `.orca/`。
- [订单结果](../../release/gpui-cancel/evidence/desktop/gp-orders-light-1366x768.png)、[只读加载](../../release/gpui-cancel/evidence/desktop/gp-loading.png)、[取消后](../../release/gpui-cancel/evidence/desktop/gp-cancelled.png)、[窄窗](../../release/gpui-cancel/evidence/desktop/gp-orders-light-670x470.png)、[模拟万行末尾](../../release/gpui-cancel/evidence/desktop/gp-10000-end.png)。

## 改动与证据

[工作台](../../native/gpui-preview/src/main.rs)仍异步等待 Tokio 任务结束。按停止后额外注册一次绘制前检查。后台任务已结束且请求序号吻合时，当帧即可恢复原编辑器。两条回调在 UI 线程上共用同一份待处理状态，只有先到的一方可以取走。停止确认或调用 abort 本身都不能解锁编辑器。任务未完成时照常等待，没有阻塞 UI、轮询任务或强制绘制。

[视图](../../native/gpui-preview/src/view.rs)收到停止后不再新建只读副本。已有副本留到终态，恢复原焦点和撤销栈。[探针](../../native/gpui-preview/src/probe.rs)增加按停止时是否已有副本 `snapshotAtStop` 及完成路径 `via`。旧版 `loadingRendered` 只能说明任务收尾时有副本，无法从它确定按键与加载绘制的先后。新版核对两者相等。基准仍等到终态 Render 后的下一帧回调，要求编辑器可写并允许再执行。

### 取消压力测试

每批预热 3 次后依次交错测三组各 30 次。代理先取得隔离 ES 8.6.1 的真实成功响应，再暂停回传。立即组随即触发停止。临界组计划在发送查询命令后 23–41 ms 停止，覆盖加载计时器附近，受调度影响的实际时间记在 `elapsed`。第三组等到只读加载帧后派发 Esc。应用耗时取界面恢复和代理观测客户端 HTTP 断开的较晚值。**没有测量 ES 服务器任务终止。**

单位为 ms，P95 按原始样本升序第 ⌈0.95 × n⌉ 项取值。只合并相同构建的三批并行版样本。开发过程的临时试跑、常规基准与旧数据均未混入。

| 构建 | 次数 | 中位数 | P95 | 最大 | 超过 20 ms |
|---|---:|---:|---:|---:|---:|
| preview.5 并行版历史 | 90 | 9.54 | 32.05 | 33.53 | 12 |
| preview.5 同探针本轮复测 | 90 | 9.48 | 20.21 | 33.29 | 5 |
| preview.6 常规版 | 90 | 8.47 | 17.02 | 23.04 | 1 |
| preview.6 并行第 1 批 | 90 | 8.62 | 17.14 | 33.43 | 2 |
| preview.6 并行第 2 批 | 90 | 8.85 | 16.90 | 33.45 | 2 |
| preview.6 并行第 3 批 | 90 | 9.15 | 19.52 | 33.67 | 2 |
| **preview.6 并行合并** | **270** | **8.84** | **18.12** | **33.67** | **6** |

同一旧探针的历史和本轮数据波动明显。应以本轮复测作为更接近的对照，仍需在其他机器验证改善幅度。

| 取消时机 | 上版复测 P95 | 新并行版 P95 | 新版超过目标 | 绘制前确认任务已结束 |
|---|---:|---:|---:|---:|
| 立即停止 | 10.64 | 9.25 | 0/90 | 18 |
| 加载临界点 | 20.65 | 18.12 | 3/90 | 35 |
| 加载后 Esc | 32.01 | 19.75 | 3/90 | 21 |

270 次中有 74 次由绘制前检查收尾，196 次由常规任务回调收尾。6 个慢样本全部走常规回调，按停止时已有只读副本。它们的后台任务约 0.11–0.14 ms 结束，HTTP 断开均在 1.22 ms 内，应用处理终态时已过 15.16–16.69 ms，之后还要等到下一帧。外部驱动包含命令文件和轮询，压力测试中位数 21.87 ms、P95 32.75 ms。仅客户端 HTTP 断开的 P95 为 1.66 ms。

### 另测并行版启动和热查询

Windows x64，125% 缩放，RTX 5070 Laptop GPU 硬件渲染。release 探针与两个无探针试用包分开验证。启动计时从创建进程前开始，首帧为工作台首个 Render 后的帧回调，判断可输入时还检查编辑器焦点。随后自动连接回环地址、选择索引、读取 Mapping。保留系统缓存。共 5 个新进程，P95 即最大值。第 5 个进程热查询和常规取消各预热 3 次再测 30 次。查询固定为单条命中的 `match_all` 与 size 20，订单校验另做。

| 项目 | 中位数 ms | P95 ms |
|---|---:|---:|
| 首帧回调 | 767.09 | 792.58 |
| 编辑器可输入 | 767.70 | 793.22 |
| 已连接可查询 | 844.17 | 854.39 |
| 驱动获知可查 | 849.49 | 859.69 |
| 热查询 | 15.47 | 17.88 |
| 常规取消 | 6.39 | 8.80 |
| 含驱动查询 | 30.86 | 32.77 |
| 含驱动取消 | 18.42 | 20.94 |

- 空闲 60.015 秒后进程树为 1 个进程。工作集 121.78 MiB，私有提交 113.53 MiB，专用显存 42.92 MiB，共享显存 1.59 MiB。只采样一次，显存独立列示。
- 正式样本前的桌面首次拉起可输入时间，常规版 1736.10 ms，实验版 1620.23 ms。正式基准 5 次均低于 800 ms，不能推断首次启动也达标。热查询仍有一次 37.29 ms 的样本。此次仅对并行版做完整启动与内存基准。Electron、Tauri 未重测，参考[三端对照](2026-12-23-gpui-workbench.md)。

## 验收边界

| 场景 | 本轮结果 |
|---|---|
| ES 8.6.1 实服 | 全新回环节点和临时目录，检查端口、版本及随机集群名后才写合成数据。订单 14 条，过滤命中 12，首批 10 个 ID、排序、中文、数组、null 与缺失字段通过。地区样例匹配 5 条。 |
| Windows 实窗 | 两版各 19 项通过。各 4 次连续停止两次后立即重跑，2 次在只读加载帧之后，另 2 次没有主动等待加载帧。核对只显示新查询的空结果，序号和 HTTP 次数正确，撤销和重做保持可用。还覆盖分栏拖动、窄窗、深浅色、表格与 JSON 复用。 |
| 模拟 | 窗口内快捷键由 GPUI 派发，字符投递用 WM_CHAR，组词由编辑器接口模拟。代理模拟 403 和万行结果。无探针 EXE 另测 ES、OpenSearch、Solr 合成响应、渲染及正常退出。 |
| 未验收 | 真实中文候选窗与实体键盘、跨显示器 DPI 切换、干净机、其他显卡和远程桌面。并行启动涉及平台补丁，保留常规版作为对照。 |

## 复现与恢复

本地恢复点 `81b416c` 为独立 N2 传输层，`7e009df` 为 preview.5 与必需的样例、实服入口。已从后者导出独立源码做离线 release 检查，另用导出的脚本和原有 preview.5 探针跑通实服 smoke。完整历史基准还依赖本机保留的上轮包与探针。旧版与新版均未提交构建产物或本地缓存。

在仓库根目录使用 PowerShell 7、Node 22 和[项目隔离工具链](../../native/gpui-preview/README.md)。已保留原版并行探针和历史记录时，以下命令可以重做对照。没有旧探针时可只运行两个构建和新版测试，直接查阅 `.orca/live/<本轮编号>/gp-*.json`。

```powershell
pwsh -NoProfile -File native/gpui-preview/windows.ps1 -Package
pwsh -NoProfile -File native/gpui-preview/windows.ps1 -ParallelStartup -Package
pwsh -NoProfile -File tests/gpui/gp.ps1 -Mode Stress -Executable .orca/gpui-startup/parallel/recorded/searchdbpad-gpui-probe.exe *> .orca/gpui-cancel/oldStress.log
pwsh -NoProfile -File tests/gpui/startup.ps1 -Set Cancellation
node tests/gpui/cancel-report.cjs --local
& .\node_modules\electron\dist\electron.exe tests/gpui/verify-cancel.cjs
```

- V1 11 项、N2 13 项测试与两个工作区的 fmt、check、Clippy 通过。GPUI 两种构建分别通过 fmt、release check、9 项 Rust 测试及 Clippy 严格警告检查。新增 3 项覆盖 abort 仍在处理、旧回调晚于重跑和正常结果保护。两个 ZIP 均回读校验唯一 EXE。
- `node native/wire/check.mjs`、`node --test tests/gpui/input-session.test.cjs` 的 19 项测试、`npm run typecheck`、`npm test` 的 343 项测试、`npm run build`、`npm run pack -- --publish never --config.electronDist=node_modules/electron/dist --config.directories.output=.orca/gpui-cancel/pack` 通过。Vite 提示已有大分块。Electron 解包使用默认图标且未签名。
- 离线页使用隔离 Electron 离屏渲染，实际窗口宽度 1160、680、391 px 下分别验证 24 种筛选组合、超时过滤和 19 张截图解码。打包及历史文件清单共 19 份校验通过。测量结束后未发现采样 GPUI 进程或测试端口残留。

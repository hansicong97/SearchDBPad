# Windows x64 默认客户端已切换为 GPUI

2026-12-24，SearchDBPad 0.5.0-rc.2。项目默认使用常规上游 GPUI。用户确认以本机验收为本地切换条件。此决定适用于本工作区和本地 Windows 包，未替换任何已安装程序，未变更系统默认应用关联、开始菜单和注册表，未对外发布。本机之外的环境见[未验证部分](#未验证部分)。

## 直接使用

[启动免安装程序](../../release/windows/0.5.0-rc.2-20261224-022552-507bd30c/win-unpacked/searchdbpad-gpui.exe)　[便携 ZIP](../../release/windows/0.5.0-rc.2-20261224-022552-507bd30c/SearchDBPad-GPUI-0.5.0-rc.2-x64.zip)　[当前用户安装程序](../../release/windows/0.5.0-rc.2-20261224-022552-507bd30c/SearchDBPad-Native-0.5.0-rc.2-x64-Setup.exe)　[SHA-256](../../release/windows/0.5.0-rc.2-20261224-022552-507bd30c/SHA256SUMS.txt)

推荐使用便携 ZIP。完整解压到新目录，运行 `searchdbpad-gpui.exe`。直接使用成品无需 Node、Electron、WebView2、Rust 或本地搜索引擎。程序需要可用的 D3D11、DirectWrite 和 Windows 组件。当前包未签名。完整操作见[原生客户端手册](../../native/gpui-preview/README.md)。

- 默认只读。连接库、分组、草稿、历史和收藏在当前账户受保护的 `%LOCALAPPDATA%\SearchDBPad.Native` 下。安装版和便携版共享这份库。保存的凭据另行封装。敏感数据不应放入可读导出文件和验收目录。
- 本轮没有读取或导入已有用户配置。需要复用已有工作时，手动选择副本，逐项预演后决定是否复制，凭据需要重填。请勿用 RC.1 恢复草稿，见[恢复修复](2026-12-24-gpui-rc2.md#草稿覆盖复现与修复)。
- 同一连接有多个查询标签。各标签分别保留查询目标、DSL、选区和结果。一个连接每次运行一个查询，不同连接可以并发。切换标签不会自动执行。关闭前会检查未保存编辑或进行中的工作。
- 回退时先保存需要的草稿和文件，处理未结束的服务器任务，退出原生版。可直接启动原有 Electron。两套库不自动同步，换回原程序不会撤销已发送的写入。原生安装程序的 `/ROLLBACK` 只恢复它保留的上一版原生程序。

## 项目命令

[package.json](../../package.json) 的根命令委托 [SearchDBPad.ps1](../../SearchDBPad.ps1)。[Cargo.toml](../../native/gpui-preview/Cargo.toml) 决定 Windows 原生版本。根 npm 包和 electron-builder 保持 Electron 的 0.4.1 元数据，`main` 保留 `dist/main/index.js`。因此运行 npm 时首行可能出现 `searchdbpad@0.4.1`。实际启动的程序版本和 SHA-256 由原生启动器校验。没有新增 npm 依赖。

| 用途 | 默认 GPUI | 显式 Electron 回退 |
| --- | --- | --- |
| 准备依赖 | `npm run prepare:native` | `npm ci` 或 `npm install` |
| 启动 | `npm start` | `npm run start:electron` |
| 开发 | `npm run dev` | `npm run dev:electron` |
| 构建 | `npm run build` | `npm run build:electron` |
| 检查 | `npm run test:native` | `npm run typecheck`、`npm test` |
| 免安装目录 | `npm run pack` | `npm run pack:electron` |
| Windows 安装包与便携包 | `npm run dist:win` 或 `npm run dist` | `npm run dist:electron:win` |
| 便携包 | `npm run dist:portable` | `npm run dist:electron:portable` |

使用 64 位 PowerShell 7。从源码开始时按[工具链说明](../../native/gpui-preview/README.md#构建)准备 Rust 和编译器。`Start` 校验本地构建和散列，程序或回执缺失时先构建。`Dev` 每次先做增量构建。也可以直接使用 `pwsh -NoProfile -File SearchDBPad.ps1 -Action Dev`。首次获取锁定依赖需要联网，后续编译均启用 `--locked --offline`。本机已具备项目缓存，另在禁网的 Cargo 模式复核了 `prepare:native`。安装程序需要 NSIS。

[Windows CI](../../.github/workflows/ci.yml)分开验证 Electron 和 Rust。原有跨平台任务显式构建 Electron，Windows 任务单独调用本地默认命令。测试入口 [checks.ps1](../../tests/gpui/checks.ps1) 也显式打包回退版。[Tauri](../../native/preview/README.md) 在自己的 `native/preview` 工作区执行，未改动其入口。

## 这一批程序和证据

打包新建 `release/windows/<批次>/`。成功后才更新 [latest.json](../../release/windows/latest.json)。再次打包时该清单会指向较新的批次。[已验收记录](../../release/windows-check/verified.json) 单独保存最近一次本机整体验收通过的批次，避免混用。此处的程序是从新构建目录生成的同版常规程序。早先的 [RC.2 对照构建](2026-12-24-gpui-rc2.md) 同时保留，二者散列不同。请按各自的清单核验。

| 文件 | 字节 | SHA-256 |
| --- | ---: | --- |
| 默认 EXE | 53,927,424 | `a81ce9fe7bc41b4fae5c6f1f8cde281343bae31fb9b6ecb309e46f3af39cb475` |
| 便携 ZIP | 21,926,331 | `f5762e89885998277b01c3c0b4e4b18b3778cb774b75979835e29842a33a0263` |
| 安装程序 | 14,197,172 | `d336fd7c2637f9e1ed98bef1499c8438edff77a5ebf8a2d257b4fe4eb11dcf48` |
| [单独的跨机验收工具](../../release/windows-check/a8baea53c2ef4109a794b2a035010616/SearchDBPad-Check-0.5.0-rc.2-x64.zip) | 70,637,127 | `664c42ef52a9c51005c2f29125b933e4abf2e77a433064cabda339520f884fd6` |

[汇总](../../release/windows-check/a8baea53c2ef4109a794b2a035010616/evidence/default.json)　[离线报告](../../release/gpui-rc2/evidence/index.html)　[完整报告 ZIP](../../release/gpui-rc2/SearchDBPad-Report-0.5.0-rc.2-x64.zip)　[报告摘要](../../release/gpui-rc2/REPORT-SHA256.txt)


## 本机验收

从本批便携 ZIP 解出唯一的 EXE，核对未安装目录和安装程序释放的主程序。三者 SHA-256 一致。校验器在独立目录保存驱动副本，只替换输出和引用路径，再核对原脚本、运行回执、程序和截图。默认版验收共 60 张图。

| 项目 | 实际验证 |
| --- | --- |
| [启动命令](../../release/windows-check/a8baea53c2ef4109a794b2a035010616/evidence/entry/result.json) | [npm start](../../release/windows-check/a8baea53c2ef4109a794b2a035010616/evidence/entry/start.png) 和 [npm run dev](../../release/windows-check/a8baea53c2ef4109a794b2a035010616/evidence/entry/dev.png) 都打开已验收的原生 EXE。[npm run start:electron](../../release/windows-check/a8baea53c2ef4109a794b2a035010616/evidence/entry/fallback.png) 可启动已构建的 Electron。三个窗口可响应、正常退出。仅使用独立测试目录，检查保护标记没有被改动。 |
| 多引擎实服 | 13/13 组，包括 ES 6.2.4、6.3.2、6.6.1、6.8.23、7.17.29、[8.6.1](../../release/windows-check/a8baea53c2ef4109a794b2a035010616/evidence/live/es8/Production.json)、9.2.0，OpenSearch 1.3.20、2.19.3，Solr 8.11.4、9.9.0 的 Core 和单机 [Cloud](../../release/windows-check/a8baea53c2ef4109a794b2a035010616/evidence/live/solr9-cloud/Production.json)。每组验证查询、结果、标签和连接切换，合计 91 项桌面检查。两版 Electron 与 N2 分别在同节点跑两页和空结果，总计 117 次对照搜索、65 项一致性检查。 |
| [编辑器与停止](../../release/windows-check/a8baea53c2ef4109a794b2a035010616/evidence/editor/stock/release-editor.json) | 10 项。无效 JSON 不发请求。向正式 EXE 发送 Unicode 窗口消息，核对[北京的 5 条订单](../../release/windows-check/a8baea53c2ef4109a794b2a035010616/evidence/editor/stock/five-orders.png)。独立标签[等待](../../release/windows-check/a8baea53c2ef4109a794b2a035010616/evidence/editor/stock/waiting.png)时 Esc 中断客户端，重跑仅发一次，返回 [1 条已支付订单](../../release/windows-check/a8baea53c2ef4109a794b2a035010616/evidence/editor/stock/one-order.png)。来回切换不重发。先取消[退出确认](../../release/windows-check/a8baea53c2ef4109a794b2a035010616/evidence/editor/stock/exit-guard.png)，再确认退出。 |
| [普通搜索取消](../../release/windows-check/a8baea53c2ef4109a794b2a035010616/evidence/search-task/stock/search-task.json) | 直连 ES 8.6.1，24,000 条合成订单。3 次停止均观察到服务端取消标志，3 次对照均自然完成。代理延迟和性能计时只验证界面与连接，其他服务和版本的任务终态仍需各自检查。 |
| 隔离安装 | [Windows PowerShell 5.1 空库](../../release/windows-check/a8baea53c2ef4109a794b2a035010616/evidence/installer-empty.json) 和 [PowerShell 7.6.9 合成库](../../release/windows-check/a8baea53c2ef4109a794b2a035010616/evidence/installer.json) 各 36 项、29 次进程运行。含安装、修复、升级、程序回退、卸载、保留文件和重装。各自核对便携与安装窗口，固定使用 `/ISOLATED`。回执检验另拒绝 [14 类错误样本](../../release/windows-check/a8baea53c2ef4109a794b2a035010616/evidence/checks/receipt.json)。 |

![默认便携版使用窗口消息输入北京后，实服返回五条合成订单](../../release/windows-check/a8baea53c2ef4109a794b2a035010616/evidence/editor/stock/five-orders.png)

### 搜狗输入法

[RC.2 实体输入记录](../../release/gpui-rc2/evidence/checks/input-rc2.json)来自常规版探针。试用者确认搜狗两次候选窗均跟随光标、无遮挡，选中“北京”后按一次 Ctrl+Z，重选后按一次 Ctrl+Enter。程序观察到两次上屏，中间恢复为空，仅发一次查询。隔离 ES 8.6.1 返回预期的 5 条订单。脚本未采集到两次组词标记，严格自动检查返回 `incomplete / marked-text-not-observed` 和非零退出码。不能由此判定组词期间的请求抑制。手动确认和程序记录各自保留，正式包的窗口消息测试另列。

### 回归和性能

- [对照构建的完整验收](2026-12-24-gpui-rc2.md)覆盖 71 个 Electron 接口或事件的操作对应关系、43 组服务测试和 32 组窗口探针，共 985 项。每种部署另核对 100 MiB 级文件的分批传输、中止及回读。模拟认证、故障和比例渲染与实服分开。相同源码下的两批程序各自保留回执，勿把对照构建的每个样本都算作当前 EXE 的实测。
- 默认入口实跑 `prepare:native`、`build`、`test:native`、`pack`、`dist:portable` 和 `dist:win`。常规原生版五组 Rust 测试合计 116 项，含只读默认与桌面能力两种构建。另核对 V1、格式与 Clippy。Electron 完成类型检查、343 个单元与契约用例、生产构建和独立解包。报告、输入与计时工具另有 37 项 Node 测试。
- 在相同节点的轮换计时中，当前 Electron 工作台和 RC.2 常规探针的目标就绪中位数为 2418.25 / 701.98 ms，空闲工作集 573.19 / 75.66 MiB，查询 P95 为 42.10 / 16.23 ms，界面恢复及 HTTP 断开 P95 为 31.19 / 9.90 ms。计入额外测试驱动读回等待，常规版停止 P95 为 26.51 ms，较 Electron 0.4.1 的 23.88 ms 慢 11.01%，超过 10% 建议线。两者的事件派发和观测路径有差异。保留全部慢样本。
- 两个原生对照构建在部分直接启动测试中各出现 39 条 libpng 色彩配置警告，来源待查。命令入口的标准错误未记录到该警告，尚不能据此判定问题消失。

## 未验证部分

- 仅在本机 Windows x64、125% 显示比例下实际验收。未验证干净机、受限账户、跨屏切换、其他显卡及真实系统 100% / 150% 缩放。未在用户系统执行注册安装、开始菜单、应用列表及注册卸载、真实在用版本的升级与系统级回退。隔离安装不注册系统项。
- 未实测无探针成品的实体输入法、其他输入法、组织证书及业务数据。原生版默认只读，主动开启写入后仍须逐项确认。查看[参数范围和限制](2026-12-24-gpui-rc2.md#旧版工作流如何对应)，包括查询 256 KiB、单次响应 8 MiB、单次导出 10,000 条等。
- 此处的结果为本机 Rust GNU 工具链。远程 Windows CI、MSVC 路径与跨平台打包未执行。未签名、未更新线上包。

## 复测

在项目根目录用 PowerShell 7 执行。已有本机工具链和项目缓存时，可先核验当前回执，避免改动打包指针。验证需要本机保留的合成环境和原始记录。

```powershell
$env:Path = "$HOME\AppData\Local\mise\installs\node\22.22.0;$env:Path"
pwsh -NoProfile -File tests/gpui/windows-release.ps1 -Stage Verify -CheckId a8baea53c2ef4109a794b2a035010616
```

需要另行打包时，先准备[本机依赖、旧版基线和隔离引擎](2026-12-24-gpui-rc2.md#复测)。完整窗口复测依赖 `.orca/bench/v041`、`native/transport/target/debug/transport-cli.exe`、ES 8 的 `release/gpui-rc2/evidence/live/es8/Workbench.json`、preview.8 测试载荷和校验过的引擎包。只给启动器传入发行目录。它创建新的测试目录、校验回环监听与随机身份、写入合成数据，最后只停止本轮节点。请勿使用现有服务和数据目录。

```powershell
npm run typecheck
npm test
npm run build:electron
npm run prepare:native
npm run build
npm run test:native
npm run pack
npm run dist:portable
npm run dist:win
pwsh -NoProfile -File tests/gpui/windows-release.ps1 -Stage All -Port 38910
```

[windows-release.ps1](../../tests/gpui/windows-release.ps1) 也支持分步执行。`-Stage Prepare` 为最新的 `dist:win` 分配新的 `CheckId`。之后用同一 `-CheckId` 和 `-Port` 依次运行 `Production`、`Entry`、`Editor`、`SearchTask`、`Lifecycle`、`Verify`。各阶段依赖前面的准备工作，失败时先核对项目工具链和已占用端口。`Verify` 复查各组证据，成功后更新已验收记录。原先的批次目录保留。安装器验收场景说明见[随包脚本手册](../../tests/gpui/windows-check.md)。

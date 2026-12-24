# SearchDBPad · 多连接与独立会话

2026-12-23，Windows x64 本地只读预览 `0.5.0-preview.8`。**建议先试常规版。** 同一窗口可打开多个连接，每个连接有自己的资源树和查询标签组。不同连接可同时查询，同一连接仍按 N2 约束一次执行一条查询。

## 试用入口

- [常规 EXE](../../release/gpui-connections/searchdbpad-gpui.exe) · [单文件 ZIP](../../release/gpui-connections/SearchDBPad-GPUI-0.5.0-preview.8-x64.zip) · [SHA-256](../../release/gpui-connections/SHA256SUMS.txt)
- [并行启动实验版 ZIP](../../release/gpui-connections/parallel/SearchDBPad-GPUI-0.5.0-preview.8-x64.zip) · [实验版 SHA-256](../../release/gpui-connections/parallel/SHA256SUMS.txt) · [平台补丁说明](2026-12-23-gpui-startup.md)
- [离线交互报告](../../release/gpui-connections/evidence/index.html) · [汇总及文件哈希](../../release/gpui-connections/evidence/summary.json) · [原始数据](../../release/gpui-connections/evidence/raw/) · [检查日志](../../release/gpui-connections/evidence/checks/)
- [同时执行](../../release/gpui-connections/evidence/desktop/stock/gp-connections-running.png) · [重跑北京订单](../../release/gpui-connections/evidence/desktop/stock/gp-connections-beijing.png) · [切回第一个连接](../../release/gpui-connections/evidence/desktop/stock/gp-connections-orders.png) · [认证失败](../../release/gpui-connections/evidence/desktop/stock/gp-connections-denied.png) · [关闭确认](../../release/gpui-connections/evidence/desktop/stock/gp-connections-confirm.png) · [窄屏](../../release/gpui-connections/evidence/desktop/stock/gp-connections-narrow.png)

两个 ZIP 均未签名，各自只含同名 EXE，请分目录解压。试用包不包含探针、Elasticsearch 或示例数据。Electron 仍为默认入口，Tauri 预览独立保留。本轮未迁移配置、接入业务数据或对外发布。

## 如何操作

1. 在左侧选择引擎、填写可选别名和地址，点击“连接”后选择索引。HTTP 限本机回环，远程需使用可信 HTTPS。仅支持无认证和 Basic。
2. 按 **Ctrl+T** 添加同连接查询，按 **Ctrl+N** 或点击左上角 **＋ 连接** 打开另一套空白表单。连接和查询各有独立编号。同名别名和同名索引也可区分。
3. 顶部点击连接，或用 **Ctrl+PageUp / Ctrl+PageDown** 循环切换。**Ctrl+Tab / Ctrl+Shift+Tab** 仅在当前连接内切页。切换不发查询。**Ctrl+Enter** 运行，**Esc** 只停止当前执行页。若执行页在同连接的后台，可点“查询 N 运行中”返回。
4. 在工具栏点击“关闭连接”。确认会中断本连接的请求并丢弃整组标签，按 **Esc** 可保留。最后一个连接关闭后会得到新的空白工作区。**Ctrl+W** 仍只关闭查询页。关闭整个窗口直接退出，连接、草稿和结果均不会恢复。

## 实现和数据边界

- [连接状态](../../native/gpui-preview/src/connections.rs)为每次连接分配新的 N2 会话和独立标识。认证、资源筛选、资源树折叠、面板显隐及当前标签随连接保存到本次进程结束。主题与分隔位置在窗口内共享。没有添加依赖或修改 V1 和 N2 的协议。
- [执行与停止](../../native/gpui-preview/src/main.rs)按窗口内不复用的标签 ID 定位所属连接，再检查请求序号、连接 ID 和目标。后台完成不改变前台焦点。切换回运行页仍使用只读副本，完成后恢复可撤销的原编辑器。[标签](../../native/gpui-preview/src/tabs.rs)换目标或关闭会中断旧字段请求，并继续校验目标选择序号。
- 从连接设置提交重连或切换引擎时，立即清空本连接全部标签的目标、字段和结果，保留各页 DSL 与 Solr 草稿。重连失败后不能沿用旧会话执行。连接成功后仍须重新选定目标。
- 用户名和密码不进入连接标题、错误或本地配置。地址、用户名、引擎变化及离开连接、提交表单、关闭 Basic、返回资源列表都会丢弃密码输入框及撤销栈。已连接的 N2 会话只在内存中使用认证信息。未实现内存物理清零、操作系统凭据库或配置持久化。别名、地址、查询及剪贴板不应包含秘密。

## 验收范围

[桌面流程](../../tests/gpui/connections.cjs)使用真实 GPUI 窗口和探针。[启动器](../../tests/gpui/gp.ps1)复用既有本机 ES 8.6.1 发行目录，逐轮检查回环端口、随机集群名和版本，使用独立临时目录、合成订单，仅停止本轮创建的节点。

| 层次 | 核对内容 |
| --- | --- |
| 单节点实服 | 两个回环地址通往同一个已核验的 ES 实例。A 可读完整合成目录，B 只能读 `orders`。两个会话同时等待查询，停止 B 后重跑得到北京 5 条，A 在后台完成后保留 12 条。按请求计数核对切换无额外查询。 |
| 回环代理模拟 | B 校验进程内随机 Basic 测试口令并模拟一次 401，认证头不转发至 ES。A 拒绝带认证头的请求。核对探针指令、事件及应用日志中不存在本次口令和完整认证头。重连失败时保留 B 草稿，清空密码并聚焦密码框，A 仍可用。 |
| 并发与关闭 | 代理先收到上游响应再暂停回传。核对单独停止、关闭有后台查询的连接、关闭正在握手或读取字段的连接均有对应的 HTTP 断开。**只能证明客户端停止和断开，未验证服务器任务终止。** |
| 桌面交互 | 验证中文预编辑保护、焦点恢复、窄屏多连接溢出、关闭最后一个连接、重连、字段与查询回调隔离。回归[上一版](2026-12-23-gpui-tabs.md)同连接标签、格式化、编辑撤销、表格、详情、空结果、异常与取消流程。 |
| 无探针包 | [实包驱动](../../tests/gpui/package-smoke.cjs)仅向自建应用窗口发送 Win32 消息，模拟 Elasticsearch、OpenSearch、Solr 响应。检查新建与切换连接、切回结果行标记、标签开关、请求数与正常退出。新连接保持未连接，不访问默认端口。 |
| 中文输入 | `InputCheck` 通过编辑器接口模拟组词、提交、撤销及重输，再执行真实 ES 查询。实体搜狗输入及候选窗观察仅见上一版记录。本轮未重新做人工输入法验收。 |

## 本机基准

使用 Windows x64、125% 缩放和 NVIDIA GeForce RTX 5070 Laptop GPU。两版构建完毕后串行执行。桌面验收进程单独记录，另外各起 5 个进程取可输入时间中位数。空闲工作集为最后一个进程空闲至少 60 秒后的单次采样。基准使用带探针的发布构建。

| 构建 | 桌面单次 ms | 5 次启动中位数 ms | 空闲工作集 MiB | 查询 P95 ms | 常规取消 P95 ms | 压力取消 P95 ms | 压力超过 20 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| preview.8 常规 | 1864.18 | 660.88 | 74.63 | 17.67 | 10.06 | 16.99 | 2 / 90 |
| preview.8 并行 | 2573.18 | 653.02 | 120.88 | 16.91 | 16.46 | 17.08 | 8 / 270 |
| preview.7 常规历史值 | 1001.31 | 986.32 | 122.91 | 16.59 | 9.18 | 16.97 | 3 / 90 |
| preview.7 并行历史值 | 1580.61 | 750.16 | 120.71 | 15.75 | 8.96 | 17.14 | 4 / 270 |

每版查询、常规取消分别预热 3 次，测 30 次。查询使用合成索引单条命中的 `match_all`、size 20，计到结果渲染后的下一帧回调。取消取界面恢复和客户端 HTTP 断开两者较晚值。压力组交错执行立即停止、加载临界停止和加载后 Esc，每组 30 次。常规版 1 批，并行版 3 批。P95 取原始数据升序第 ⌈0.95 × n⌉ 项。上表历史值来自[上版汇总及对应的原始样本](../../release/gpui-tabs/evidence/summary.json)。

单次桌面拉起变慢。常规版进入 `main` 前用时 1265.35 ms，并行版创建应用至平台就绪间隔 1481.61 ms。两版在窗口回调内创建工作台均约 1.3 ms。这些标记无法证明具体系统或驱动原因，也不能视为整机冷启动基准。工作集只测了单连接单页空闲状态，不能据此推断多连接峰值或固定内存节省。

常规版两条、并行版八条超过 20 ms 的压力样本均在加载临界或已加载时出现，最慢约 33.52 ms。这些样本中从绘制标记到下一帧回调约 16.5–16.9 ms，客户端 HTTP 断开均低于 1.1 ms。20 ms 目标未逐次达成。

### 同节点交替复测

由于并行版常规取消 P95 较历史值高，追加一次[交替复测](../../tests/gpui/paired.cjs)。只读上版探针并核对 SHA-256。四个构建共用一个新建的隔离节点，每组四次启动，共四组。每个构建在各位置出现一次，每次独立预热后测 30 次查询和 30 次立即取消。下表每项 P95 由每构建 120 个样本合并计算，未混入上表。离线报告附有全部 16 轮原始记录。

| 构建 | 4 次启动中位数 ms | 查询 P95 ms | 常规取消 P95 ms | 超过 20 ms |
| --- | ---: | ---: | ---: | ---: |
| preview.7 常规 | 653.69 | 16.25 | 10.95 | 0 / 120 |
| preview.8 常规 | 656.70 | 15.67 | 10.35 | 0 / 120 |
| preview.7 并行 | 667.07 | 15.76 | 10.50 | 0 / 120 |
| preview.8 并行 | 669.62 | 16.62 | 10.21 | 0 / 120 |

同节点复测没有稳定复现并行版常规取消的差距。新版并行查询 P95 仍略高于旧版。启动补丁在这次同机对照中未表现出稳定优势，常规包维持优先试用。

## 检查与局限

- 两版均通过 `cargo fmt`、离线发布模式的 `check`、16 项测试、Clippy 拒绝警告、带与不带探针的发布构建。核对 ZIP 仅含 EXE，回读压缩包内的字节与可执行文件校验值一致。
- 两版各通过 35 项 GPUI 桌面检查、一次模拟输入检查与三种引擎的无探针窗口验收。离线报告包含 58 张探针桌面截图和 18 张实包截图。在本机隐藏 Electron 渲染器用 1160、680、390 目标宽度检查文件哈希、逐批过滤、六个场景入口、交替复测链接和 76 张图的解码。部分 PNG 有色彩配置提示。
- V1 核心 11 项、N2 传输 13 项测试通过，另核对两工作区格式、编译和 Clippy。执行 `node native/wire/check.mjs` 核对三种引擎、21 个能力标志与 14 个错误码。输入驱动 22 项测试通过。
- Electron 使用 Node 22.22.0，完成 `npm run typecheck`、`npm test`（343 项）、`npm run build` 和下方本地解包检查。仍有构建分块体积提示，打包使用默认图标且没有签名。未复测 Electron、Tauri 桌面功能。
- 尚未验证两台独立集群、真实认证和远端 HTTPS、真实 OpenSearch/Solr、干净机、多种显卡、不同 DPI 或长时多连接内存峰值。常规版沿用上游 GPUI。并行实验版仍隔离应用平台补丁，升级框架时需要重新核对归档、插入位置和输入兼容性。
- 下一阶段建议按连接、引擎和目标分区做会话内历史与收藏，并核对敏感查询的保留和清除。跨重启保存时应先确定独立配置目录、凭据库引用与凭据失效处理。继续保留旧客户端数据边界。

## 复测

在仓库根目录用 PowerShell 7 执行。沿用[项目隔离工具链](../../native/gpui-preview/README.md)，两版构建完成后再串行跑桌面和性能测试。脚本会更新本轮同名产物，复测前可另存本轮报告。上一版对照只读 `release/gpui-tabs/evidence/`。

```powershell
$env:Path = "$HOME\AppData\Local\mise\installs\node\22.22.0;$env:Path"
pwsh -NoProfile -File native/gpui-preview/windows.ps1 -Package
pwsh -NoProfile -File native/gpui-preview/windows.ps1 -Package -ParallelStartup
pwsh -NoProfile -File tests/gpui/startup.ps1 -Set Connections
pwsh -NoProfile -File tests/gpui/gp.ps1 -Mode Paired *> .orca/gpui-connections/Paired.log
node tests/gpui/tabs-report.cjs --connections --paired
& .\node_modules\electron\dist\electron.exe tests/gpui/verify-cancel.cjs --connections
```

交替复测额外需要 `.orca/gpui-tabs/` 内的两份上版探针。仅使用历史报告作对照时可省略 `-Mode Paired` 整行及汇总命令中的 `--paired`。只复测桌面和模拟组词可分别运行 `pwsh -NoProfile -File tests/gpui/gp.ps1 -Mode Desktop` 与 `pwsh -NoProfile -File tests/gpui/gp.ps1 -Mode InputCheck`。需要实体输入时使用 `-Mode Input` 并遵循窗口底栏。不要将带探针的程序用于业务数据。

仓库检查可在没有桌面测量时执行。

```powershell
node --test tests/gpui/input-session.test.cjs
node native/wire/check.mjs
npm run typecheck
npm test
npm run build
npm run pack -- --publish never --config.electronDist=node_modules/electron/dist --config.directories.output=.orca/gpui-connections/pack
$env:RUSTUP_HOME = "$PWD\.orca\phase1-rust\rustup"
$env:CARGO_HOME = "$PWD\.orca\phase1-rust\cargo"
$env:Path = "$PWD\.orca\phase2-binutils\mingw64\bin;$env:CARGO_HOME\bin;$env:Path"
rustfmt --edition 2024 --check native/gpui-preview/parallel.rs
foreach ($file in 'native/Cargo.toml','native/transport/Cargo.toml') {
    cargo fmt --manifest-path $file --all -- --check
    cargo check --manifest-path $file --workspace --all-targets --locked --offline
    cargo test --manifest-path $file --workspace --locked --offline
    cargo clippy --manifest-path $file --workspace --all-targets --locked --offline -- -D warnings
}
```

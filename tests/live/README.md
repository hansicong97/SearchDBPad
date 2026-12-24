# Windows 原生验收

在仓库根目录用 PowerShell 7、Node 22 和[原生工具链](../../native/gpui-preview/README.md)执行。工作目录和日志使用合成数据。切勿把工作目录指向用户配置或真实服务。

```powershell
npm ci
npm run typecheck
npm test
npm run build
npm run pack
npm run dist:win
```

typecheck 校验 V1 协议。test 包含协议检查、Node 测试和 Rust 原生测试，需要允许本机回环。pack 生成解包目录。dist:win 生成 NSIS 和便携 ZIP，依据 release/windows/latest.json 核对本次目录和 SHA256SUMS.txt。

## 隔离桌面

在完成 build 并配置好 Rust、链接器的终端中构建测试数据生成器。单独启动子 shell 以隔离环境变量。界面驱动按逻辑坐标工作，点击前检查窗口尺寸和缩放。

```powershell
$env:CARGO_TARGET_DIR="$PWD\.orca\windows\out"
cargo build --manifest-path native/desktop/Cargo.toml --release --locked --example v8-fixture
pwsh -NoProfile -File tests/gpui/v8-window.ps1 -Width 1366 -Theme light -Steps 'home;100,188;931,537;104,253;browse;335,103;310,148;=status;487,148;=failed;310,182;=amount;476,182;filtered;460,105;dsl;280,105;result;51,254;117,284;saved;117,284;reuse;1207,151;=超时;searched'
pwsh -NoProfile -File tests/gpui/v8-window.ps1 -Width 800 -Theme dark -Steps 'home;100,188;648,537;104,253;browse;335,103;310,148;=status;487,148;=failed;310,182;=amount;476,182;filtered;460,105;dsl;280,105;result;51,254;117,284;saved;117,284;reuse;641,151;=超时;searched'
pwsh -NoProfile -File tests/gpui/v8-window.ps1 -Width 1366 -Theme light -Steps '154,66;new;944,144;100,188;930,537;110,220;loading;277,104;cancelled;106,287;error;107,319;empty;107,254;1345,103;info;1208,22;confirm'
```

交换 light 和 dark 复测。脚本创建独立目录，启动回环模拟器并截图至 .orca/v8-主题-宽度-步骤.png，同名截图会更新。比对 [V8 计划](../../docs/plans/2026-12-24-v8-native.md)。确认初次请求 size=50，应用筛选后 status 为 failed 且 amount 降序，打开 DSL 不触发搜索，执行后才提交相同条件。检查收藏复用、中文搜索、加载、取消、403、空表和信息栏。字符注入无法验收输入法候选窗。另行手测键盘焦点、读屏、不同 DPI 和安装升级。

## 独立验证

run-local-es.ps1 仅适用于另行授权的一次性 Elasticsearch 6/8 本地发行目录。-Mode probe 检查协议，-Mode nativeui 使用 tests/native-ui/run.cjs 独立预览驱动。两项均需指定 -Distribution。它们不覆盖 GPUI 实窗，也不证明完整引擎矩阵兼容。

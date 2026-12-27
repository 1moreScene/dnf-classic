# UI 预览窗口与素材

`crates/client` 是 Rust 窗口与软件渲染基础设施，使用固定版本 `winit 0.30.13`、`softbuffer 0.4.8`、`swash 0.2.10`。格式与字体调研只使用本地客户端和 EXE；依赖按 `Cargo.lock` 获取，API 查阅本机 crate 源码，没有搜索互联网或 GitHub 的 DNF 实现。

## 素材目录

```text
dnf-client/
  Script.pvf                 原客户端完整 PVF，直接读取、供后续原格式写回
  ImagePacks2/ui_*.npk        8 个按需选择 IMG 后重打包的新 NPK
  Fonts/*.ttf                原客户端的 4 份 TTF
  native/ui-numbered.str     固定 EXE 的 FILE/115 编号词条，原始 CP949 正文
  ui-resources.json          来源、正文摘要、依赖和同名版本选择记录
  regression/congcong.npk    原始异常 IMG 回归素材，仅开发测试使用，不挂载到游戏
```

`Script.pvf` 是完整的 91,433,472 字节原文件，初始 SHA-256 与版本清单一致。没有提取到磁盘的 UI、ANI 或其他 PVF 条目镜像。运行时直接使用 `dnf_pvf::Archive` 读取当前 PVF，通过 CRC 验证，允许使用原格式写回后的 PVF；清单中的来源 SHA 仅用于追溯，不能将可编辑 PVF 锁定为原始字节。

`native/ui-numbered.str` 来自 EXE 内资源 FILE/115，按 `0x00B2E6F0` 的 `XOR 0xBD` 解开；它不是 PVF 条目。UI 整数词条与 `stringtable.bin` 的索引是两种不同的引用。

IMG 依赖包括 14 个 UI 的直接引用、7 个 ANI 的传递图像路径，以及公共控件预载图像 12、16、70；工厂依赖为 14 个 IMG；新增真实数字与分隔符示例的 PvpTimeCount.img 后，合计 15 个 IMG、8 个新 NPK、1,447,486 字节。重打包通过本地 `dnf-npk-maintenance` 技能执行，保留原 IMG 全部字节、编码文件名字段和 32 字节不解释区域，没有把来源整包复制到项目。重新构建：

```powershell
cargo build --workspace --locked
.venv/Scripts/python.exe tools/ui_resources.py
```

工具重复执行只接受相同正文，已有输出变化时停止，不覆盖本地修改。它也不会覆盖已修改的 PVF。来源素材和服务端目录均保持只读。

换电脑时只需从 Git 获取项目文件、迁移整个 `dnf-client/`，并用 `python tools/configure_sources.py --client 本机Citris-60目录` 登记该电脑已安装的原客户端。重打包脚本默认位于仓库的 `.agents/skills/dnf-npk-maintenance/scripts/npk_maintenance.py`，无需迁移个人 skill。已有素材无需重新生成；源目录枚举顺序可能因电脑而异，迁移已有资源清单及对应新包能保留此前明确选定的 IMG 版本。

`Popup.img` 和 `Popup02.img` 在来源的两个 NPK 中同名异文；`WindowCommon.img` 同名但正文一致。EXE `0x00B81D70` 按文件系统枚举逐包加载，既有目录证据证明后插入同名条目覆盖先前记录。本次记录本机来源目录的实际枚举快照，选择快照中的后插入版本；不把它称为所有系统上固定的文件名排序。新包已经消除同名歧义，运行时遇到任何重复挂载路径明确失败。全部候选与选取来源见 [ui-assets.json](ui-assets.json)。

## 运行与验证入口

```powershell
cargo run -p dnf-client -- --ui ui/simpleid/simpleidmylimitpopup.ui
target/debug/dnf-client.exe --ui ui/powerwar/joinpower.ui --screenshot artifacts/joinpower.png
target/debug/dnf-client.exe --render-all artifacts/ui-preview
target/debug/dnf-client.exe --window-smoke
cargo run -p dnf-client --example all_controls -- --interactive
cargo run -p dnf-client --example native_tabs -- --interactive
```

`dnf_client::window::open` 是实际 PVF 和两个示例共享的窗口后端，按当前画布尺寸创建窗口，并据此映射鼠标和输入法候选位置。全控件和原生页签示例都使用桌面宽屏。示例中的类型和选择状态标注每帧更新。手工验收步骤见 [UI 控件接口](ui-controls.md)。

桌面 UI 预览、回放和字体样本使用 854×480 宽屏画布。控件沿用居中原点，读取截图时横坐标增加 107 列。实际窗口与离屏 PNG 共享 IMG 解码、颜色转换、Alpha 合成、字体及控件绘制。窗口缩放保持比例并居中，鼠标坐标反向变换；命中从后绘制控件开始，禁用或隐藏控件不会接收输入。四态按钮、勾选和单选使用公共路径，不根据控件名称添加技能或窗口特判。Escape 关闭弹出列表或取消预编辑，关闭窗口结束预览。

当前已为十五种 PVF 工厂记录接入绘制消费者，来源 14 个 UI 的 120 个控件均完成加载和绘制，没有 `pending`。公共接口涵盖数字、单行编辑、列表、组合框、垂直滚动、UI 动画及显式三段时间显示。原生 `CNTab` / `CNTabGroup` 另有代码创建封装。十五种工厂并非官方全部控件，原生类覆盖和未完成类型见 [原生控件清单](ui-native-controls.md)；完整用法见 [UI 控件接口](ui-controls.md)。预览空背景只是工具画布，不代表游戏窗口业务已还原。声音路径为通知，声音设备播放和游戏 ANI 碰撞消费者仍未实现。

`--events input.json --screenshot output.png` 或 `--events input.json --inspect` 用于 Python 离屏自动化，支持逻辑坐标、鼠标、滚轮、键盘、输入法预编辑与提交、内存剪贴板、全部控件 setter、动画时钟及原生分组；不控制用户桌面。`--window-smoke` 创建隐藏窗口、提交真实表面并自动退出。所有验证避免 computer-use。

统一检查入口为 `python -X utf8 tools/verify_ui.py`，含固定 EXE 证据再生成比较和 Windows / 已安装 macOS 目标的编译。专项测试：`python -X utf8 -m unittest discover -s tests -p test_ui*.py -v`；原格式写回另运行 `-p test_pvf_write.py`。素材测试验证来源与新包的每个 IMG 正文、编码名称和不解释区域，全部 1,176 帧像素与独立 Python 解码一致。字体测试从 PVF 读取参数，核对宽度、对齐、行数和 RGB 的低位截断，以及非零描边、加粗开关。

## 游戏窗口的 FPS 和 ping

游戏窗口在场景、弹窗、转场遮罩与光标绘制完成后，使用公共字体将两项读数分别右对齐在逻辑画布右上角。两项都四舍五入到整数，缺少样本时显示 `--`。纯控件预览和离屏回放不统计窗口提交次数。

固定版本 `raw-exe/DNF.exe` 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。以下是本地静态指令证据。

- `44B878 → 44B480` 每次调用累加帧数。`44B4B0…44B4BD` 要求间隔至少 100 毫秒，`44B586…44B59C` 对检查次数取模 10，`44B5E4…44B624` 将帧数乘 1000 再除以经过的毫秒写入 `108C768`。`44B6B5…44B6F4` 分别递增检查次数和帧数。REA 记录 `ev_b6858928e67995a006892951d75fd6e07007143b85f8b39a7554c5809c278770`。
- `A54CAC…A54CB7` 判断界面标志后调用 `A483E0`。`A484A1…A484DD` 经 `4497E0` 读取当前帧率，以 `EBAB98` 的 `fps : %.3f` 绘制，随后另取平均帧率。REA 记录 `ev_e5f1a901cfe53ce08ffe9c27d8dc79a197151d1c0a9e1a1efc02d5123b597636`。
- `A4BDE6…A4BDEE` 加载 `pingsign.img`，`A42510 → BDED20 → BE2640 → BE5330` 使用对等连接槽位。`Citris60-Server` 的 `PeerNetworkHandlers.cs` 接收 UDP 统计。两处都未证明存在频道数值 ping 的请求应答。REA 记录 `ev_919b51ffcc3f1e7da06115f87e44c46902b2275dc343d2d42d0d53b7bc6c95b1`。

本项目按需求常驻显示整数。FPS 以成功提交窗口表面的单调时钟为准，首次满 100 毫秒取样，此后每十次检查更新。

ping 使用[频道应用层心跳](../../crates/protocol/src/channel_rtt.rs)。网络线程在登录和换线成功后先发心跳再请求名册，此后每秒发起一次测量。单调时钟从写入本次命令前开始，收到完整的同号应答后停止。读数包含两端调度、网络往返和服务器处理时间。窗口只在显示时四舍五入到毫秒。模拟器或本地代理提前确认 TCP 数据时，客户端仍会等到频道实际应答。

这是本项目的延迟测量方式。原版 [B1DF0E 的 120 PVP_HEART_BEAT](../pvf-script/pvp.md) 使用空正文，决斗中的十秒计时保持原样。原版证据没有表明城镇会用它测量延迟。[频道分派](../../crates/server/src/main.rs)和[决斗处理](../../crates/server/src/party/pvp.rs)在战斗中回 `[1]`，非适用状态回 `[0, 19]`。两种完整应答都能证明本次往返完成，后者仍是状态拒绝。空命令 0 没有固定应答，保留原二十秒保活。

相同命令的应答没有请求序号，按同一条 TLS 连接上的发送顺序配对。测量请求只允许一条在途，额外的决斗请求独立登记。主动测量的回复在协议层消费，决斗自身的回复仍按原顺序交给场景。半帧、其他通知和无对应请求的回复都不刷新样本。五秒未刷新显示 `--`，迟到应答不能占用下一次请求。进入频道目录的另一种帧格式之前收完已有心跳，换线、注销或断开时丢弃旧样本。

`cargo test -p dnf-protocol --lib channel_rtt` 覆盖配对、超时、迟到应答和决斗交错。另可将 `DNF_HEARTBEAT_ROOT` 指向含有 `native/connection.json` 和 `Script.pvf` 的发布资源目录，运行 `cargo test -p dnf-protocol --lib channel_rtt::tests::published_channel -- --ignored --exact --nocapture`，仅执行 TLS、PVF 和七次心跳，不注册或登录账号。

`python -m unittest discover -s tests -p test_window_metrics.py -v` 在 Windows 使用临时频道测试。隐藏窗口配合 `DNF_FRAME_PROFILE` 和 `DNF_FRAME_PROFILE_FRAMES` 提交指定帧数，设置 `DNF_FRAME_PROFILE_PNG` 可保存最后提交的逻辑画布。测试逐帧复算 FPS，核对右上角像素、在线和离线读数及注销状态。

## PVF 原格式写回

```powershell
target/debug/pvf-tool.exe replace dnf-client/Script.pvf ui/test/testbutton.ui edited.ui output.pvf
```

只替换已有条目，输出完整归档，见 [PVF 容器](../pvf-script/container.md)。输出不存在才创建；不会覆盖来源客户端或已有目标。这里的“原格式”指相同容器编码和校验契约，不宣称找到了原官方编辑器的写入函数。

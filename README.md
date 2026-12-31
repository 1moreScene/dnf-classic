# dnf-classic

以本地 Citris 60 客户端为基准，使用 Rust 逐步还原 DNF60，目标为跨平台运行。

技能与对象重构参阅 [0627 API 与 Citris-60 Rust 公共能力对照](docs/skill-architecture/README.md)、[类与角色分派索引](docs/skill-architecture/classes.md)和[离线检索页](docs/skill-architecture/index.html)。API 命名参考 0627，只去掉 Squirrel 注册使用的 `sq_` 前缀。

目前已建立资源版本清单、Rust workspace、PVF 原格式读写、二进制 ANI 与完整 UI 记录解析、标签清单、NPK / IMG 读取器，以及 UI 窗口、离屏渲染、公共文字样式和[音效与背景音乐](docs/resources/audio.md)。运行时代码使用 Rust，Python 用于素材打包、静态证据和自动化验证。游戏 ANI 碰撞和角色受击已接入独立本地验证，范围见下文。完整游戏运行及其他脚本语义仍在开发。

## 许可证

本仓库的原创源代码统一采用 [GNU Affero 通用公共许可证第 3 版](LICENSE)（`AGPL-3.0-only`），包括客户端、服务端、公共库、工具和测试代码。

分发基于本项目的衍生作品时，须将整个衍生作品按 AGPLv3 授权。分发原版或修改版的可执行文件时，须按许可证第 6 条向接收者提供该版本的完整对应源码，包括所做的修改和必要的构建脚本。

如果你修改了程序并让用户通过网络与修改版远程交互，须按许可证第 13 条，在显著位置向所有这些用户提供通过网络免费获取该版本完整对应源码的途径。例如，运营修改版服务端时，即使不分发服务端程序，也须向连接该服务端的玩家提供上述途径。

本许可证不授予对第三方游戏素材、原客户端程序或参考服务端文件的使用或分发权。这些内容的权利归各自权利人所有。

## 配置与构建

Windows 上构建鸿蒙 ARM64 客户端可执行 `.\build-hap.cmd`。首次构建的频道配置、SDK 选择、调试签名和验证方法见[鸿蒙 HAP 构建](deploy/ohos/README.md)。

服务端默认连接 MySQL 8。首次建库、旧 SQLite 存档迁移、开发机专用实例和公网部署配置见[MySQL 角色库](docs/resources/mysql.md)。本机已建库时直接用原启动项，后续进度只写入 MySQL。性能基线与 50 人复测见[服务端性能](docs/resources/server-performance.md)。

注册和登录前强制校验两端实际加载的完整 `Script.pvf`。更新后须同时重启新版客户端和服务端。公网部署前先核对[频道校验、对外地址和端口](docs/resources/public-server.md)，仅转发频道入口不足以支持完整联机。

[Ubuntu 一键部署](deploy/ubuntu/README.md)用 `sudo /usr/bin/python3 -I dnf-server-linux-x86_64.pyz` 输入公网 IPv4 和端口，自动安装 MySQL、签发 TLS 证书并启动服务。手动部署使用 `--network` 配置固定监听和端口映射。systemd 服务写入 `/var/log/dnf-classic/server.log`，工作区开发服写入 `runtime/logs/server.log`，可用环境变量 `DNF_SERVER_LOG_DIR` 指定独立目录。

服主将安装器生成的 `/opt/dnf-classic/client/connection.json` 放到新版客户端的 `dnf-client/native/` 后打包。玩家直接启动 `dnf-client.exe`，无需安装证书。

需要 Rust/Cargo 与 Python 3.11 或更新版本。本次使用 Rust 1.97.1、Cargo 1.97.1、Python 3.13.17 验证，Rust 最低支持版本未单独验证。用 `python tools/configure_sources.py --client 本机Citris-60目录` 登记原客户端安装位置。当前使用的参考服务端文件已按原版本清单逐字节保存在 `references/Citris60-Server`，默认无需另装服务端；完整服务端调研仍须取得完整来源。也可通过 `--server` 指定另一份参考目录。运行时与验证工具只读来源，NPK 素材维护通过仓库内独立 skill 执行并单独记录版本，不将整个来源 NPK 复制进项目。

```text
cargo build --workspace --locked
python -m venv .venv
```

Windows：

```text
.venv\Scripts\python -m pip install -r requirements-dev.txt
.venv\Scripts\python tools/verify.py
```

Linux/macOS：

```text
.venv/bin/python -m pip install -r requirements-dev.txt
.venv/bin/python tools/verify.py
```

验证通过 Python 统一执行：Rust 格式检查、Clippy、构建、全量来源哈希、全量条目 CRC32、清单可重复生成，以及独立 Python AES/CRC 实现与 Rust 的逐条目内容、全部文本标签计数比对。测试还用人工构造归档覆盖损坏、截断、异常长度、不同密钥、不同编码和词法诊断。验证报告写入 `artifacts/verification.json`。

ANI 校验另对全部二进制 ANI 比较独立解析结构、参数计数与诊断集合，并对每个成功条目执行逐字节重编码验证。版本清单发现差异时仍继续这些独立检查，但总退出码保持失败，不自动更新版本基准。

实际平台验证结果见 [verification.md](docs/verification.md)。跨平台是实现目标，未执行的平台不视为已经通过验证。

## 客户端和服务端合并安装包

Windows x64 安装程序在当前用户开始菜单的 DNF Classic 下创建两个快捷方式。macOS 安装包只支持 Apple Silicon，安装到 `/Applications/DNF Classic`。先打开 `DNF Classic Server`（macOS 为 `DNF Classic Server.command`），保持服务端窗口运行，再打开 `DNF Classic`。两端默认连接本机 `localhost:18002`。macOS 和 Windows 的安装版均需先按[角色库文档](docs/resources/mysql.md)准备数据库和配置。升级前关闭两端并备份 MySQL 和本机配置。

发布版客户端启动时将标准错误写到独立的 UTF-8 文件 `client-<时间戳>-<进程号>.log`，包括错误链、渲染诊断和 Rust 默认 panic 输出。保留最近 10 次启动的日志。Windows 在 `%LOCALAPPDATA%\dnf-classic\logs`，macOS 在 `~/Library/Logs/dnf-classic`。离屏检查的 JSON 仍写到标准输出。

在 Apple Silicon 构建机准备好客户端资源、Windows 对话字体、Rust 目标、Xcode、cargo-xwin、llvm-lib、NSIS 和 7zz 后运行以下命令。打包工具只封装已构建的程序，构建和打包之间请保持脚本资源不变。

```sh
cargo build --locked --release --features packaged -p dnf-client -p dnf-server --bins
.venv/bin/python tools/package_desktop.py macos-arm64
RUSTFLAGS="-C target-feature=+crt-static" cargo xwin build --locked --release --target x86_64-pc-windows-msvc --features packaged -p dnf-client -p dnf-server --bins
.venv/bin/python tools/package_desktop.py windows-x64
```

安装包和 SHA256SUMS.txt 写入 `artifacts/release/<版本号>/<平台>/`。两种包均解包并逐文件核对。macOS 还核对本地临时签名，并用临时用户目录运行日志、注册、入城和重启读档测试。交叉构建不执行 Windows 安装程序。脚本不执行 Developer ID 签名、公证或 Windows 代码签名。

## Windows x64 独立客户端安装包与服务端文件

在配好项目资源、Rust MSVC 工具链、Python 3.11+ 和 Inno Setup 7 的 Windows 电脑上执行

~~~powershell
python -X utf8 tools/package_windows.py
~~~

也可以用 `--iscc` 指定 ISCC.exe 的路径。脚本按工作区版本号构建 Release，在临时目录静默安装并逐文件校验资源，验证注册、建角、入城和重启后读档。通过后将简体中文安装包、单文件服务端和 SHA256SUMS.txt 写入 `artifacts/release/<版本号>/windows-x64/`。使用 `--verify-only` 可对已有发布包和当前资源重新验证。安装包不含本机键位、DNF.cfg、角色库和私钥。

在同一 Windows 用户下，将 `dnf-server.exe` 放在可写目录并启动，再运行安装好的客户端。两端默认使用 `localhost:18002`，仅监听本机。若端口已被开发服占用，先关闭开发服。验证脚本遇到占用会选用临时回环端口。首次进入请注册账号。服务端已内嵌 Script.pvf、Strings/etc.txt 和 Strings/quest.txt，服务端从 EXE 同级的 `runtime/mysql/server.json` 读取连接配置，本机回环证书和私钥保存在 `%LOCALAPPDATA%\dnf-classic\runtime\tls`。升级时先关闭服务端，备份 MySQL 和本机 runtime，再按版本要求更新。

## 换电脑开发

源码、固定 EXE、正式证据、参考文件和维护工具随 Git 仓库保存。每台电脑自行安装同版本原客户端，**额外只需备份和迁移整个 `dnf-client/`**；`artifacts/`、`target/`、`.venv/`、个人 Codex skill 目录和旧的本机配置均无需迁移。

克隆仓库会带上 [中文编号词条覆盖表](dnf-client/native/ui-numbered-override.str)。这是 `dnf-client/` 中由 Git 跟踪的文件。迁移其余资源时请合并目录，保留仓库中的覆盖表。项目文案修改只编辑这份 UTF-8 文件，提交后随代码同步。两份原始 STR 仍按来源校验。[词条格式和验证方法](docs/resources/message-dialog.md#项目中文词条覆盖表)

安装下文的 Python 开发依赖后运行 `python tools/verify_client_resources.py`。除核对图片包、音效包、音乐和字体的文件摘要外，还会从本机 Script.pvf 的地图重新查怪物、投掷物附层和声音。发布工具也会执行这项检查。

查找某张图由哪个场景挂载、需要迁移哪个 NPK，请搜索[客户端 IMG 总表](docs/resources/client-img.tsv)。发行前和暂存后都核对这份表。[首轮 1,092 个候选的逐项判定](docs/resources/client-img-review.tsv)列出各自的脚本、Rust 调用位置和采用依据。旧目录缺少 `dungeon-object-layers-resources.json` 时，可从本机 Citris-60 运行 `python tools/battle_object_resources.py` 重建清单与图包。检查解包目录、核对来源和更新总表的方法见[客户端 IMG 审查记录](docs/resources/client-img.md)。

如果迁移的旧版资源已有地下城入口清单，但缺少罗特斯音效或下列副本增量包，先配置本机 Citris-60，按顺序补齐。各组会复用已经打包的图像和声音。

```text
python tools/spine_lotus_resources.py
python tools/audit_fortress.py --pack
python tools/audit_antberr.py --pack
python tools/audit_gbl.py --pack
python tools/audit_charnak.py --pack
```

已有基础角色、怪物和诺伊佩拉 APC 素材的旧目录，还需补齐职业技能清单及怪物原生动作的声音。公共脚本会生成神枪手、格斗家及其转职和次数显示所需的增量包。魔法师各组依次复用已挂载的素材。保留仓库自带的决斗场清单与 `ImagePacks2/pvp_90cn.npk`。

```text
python tools/common_skill_resources.py
python tools/mage_resources.py
python tools/elementalist_resources.py
python tools/battle_mage_resources.py
python tools/summoner_resources.py
python tools/witch_resources.py
python tools/audio_resources.py --monster-hits
```

再重建[地下城任务地图、怪物和声音](docs/resources/dungeon-entry.md#任务开放的地下城资源)。`--check` 会在临时空目录里重新生成同一批增量文件并比对。完成后重新编译并重启客户端和服务端。

```text
python tools/dungeon_entry_resources.py
python tools/dungeon_entry_resources.py --check
python tools/verify_client_resources.py
```

这些命令依赖已生成的基础资源清单。换电脑时仍需迁移完整的 `dnf-client/`，单独克隆 Git 仓库无法取得未跟踪的资源。

合并资源后，安装 Rust/Cargo 和 Python，再执行：

```text
python -m venv .venv
```

Windows 示例（替换原客户端路径）：

```text
.venv/Scripts/python -m pip install -r requirements-dev.txt
.venv/Scripts/python tools/configure_sources.py --client "E:/Games/Citris-60"
cargo build --workspace --all-targets --locked
cargo run -p dnf-client -- --ui ui/simpleid/simpleidmylimitpopup.ui
cargo run -p dnf-client --example all_controls -- --interactive
cargo run -p dnf-client --example native_tabs -- --interactive
```

Linux/macOS 将 Python 路径换为 `.venv/bin/python`。本机配置中的相对目录以项目根目录为基准；`CITRIS_CLIENT` 和 `CITRIS_SERVER` 可临时覆盖配置，不写入 Git。迁移后无需重新打包已有素材，也不会覆盖已编辑的 PVF。

`dnf-client/regression/congcong.npk` 是只含原始异常 IMG 的按需重打包回归素材，不由游戏运行时挂载。[固定清单](docs/resources/npk-regression.json)记录原包、原 IMG 与新包的哈希，测试仍要求原异常在第 38 帧失败。它取代测试对旧电脑原包备份绝对路径的依赖。若未迁移该文件，可从原始安装包执行 `python tools/npk_regression.py` 重建；已维护的来源须用 `--source` 明确指定原始包。

维护 skill 位于 [.agents/skills/dnf-npk-maintenance](.agents/skills/dnf-npk-maintenance/SKILL.md)，打包工具默认直接使用其中的脚本。`python tools/verify_portability.py` 会在独立临时目录复制项目和素材、重新登记本机安装路径，再执行全量 Python 测试、维护工具测试和素材重建；不复制旧配置或历史 `artifacts`。该检查复用已编译程序，构建由上面的 Cargo 命令独立验证。

NPK / IMG 单独运行 `.venv\Scripts\python -X utf8 tools/verify_npk_img.py`，核对全部 NPK 正文、IMG 帧字段及派生偏移，并用独立 Python 解压逐包分类样本。工具区分原始安装与已有维护记录的版本；两种版本均须逐包匹配已记录哈希和对应诊断，未知改动仍失败。本机 `congcong.img` 已按用户确认从源包移除；按需重打包的原始异常素材仍用于精确重现其边界错误，运行时不添加兼容规则。接口、命令及验证范围见 [Rust NPK / IMG 读取器](docs/resources/npk-img-rust.md)，素材修改见[版本记录](docs/versions/npk-maintenance.md)。

IMG 压缩编号 1 已依据[本地 EXE 专项证据](docs/resources/img-compression-1.md)实现短头、正文坐标和原始像素读取；当前素材无此编号样本，另用受限指令解释和构造数据验证，保留纹理输入路径的限制。

## 使用 PVF 工具

将以下 `PATH_TO_SCRIPT_PVF` 替换为配置中客户端的 `Script.pvf` 完整路径。命令行参数不读取本机来源配置，可独立使用。

```text
cargo run -p dnf-tools --bin pvf-tool -- info PATH_TO_SCRIPT_PVF
cargo run -p dnf-tools --bin pvf-tool -- list PATH_TO_SCRIPT_PVF character/swordman/
cargo run -p dnf-tools --bin pvf-tool -- read PATH_TO_SCRIPT_PVF character/swordman/swordman.chr
cargo run -p dnf-tools --bin pvf-tool -- tokens PATH_TO_SCRIPT_PVF character/swordman/swordman.chr
cargo run -p dnf-tools --bin pvf-tool -- ani PATH_TO_SCRIPT_PVF character/swordman/animation/stay.ani
cargo run -p dnf-tools --bin pvf-tool -- ani-verify PATH_TO_SCRIPT_PVF
cargo run -p dnf-tools --bin pvf-tool -- ui PATH_TO_SCRIPT_PVF ui/test/testbutton.ui
cargo run -p dnf-tools --bin pvf-tool -- ui-verify PATH_TO_SCRIPT_PVF
cargo run -p dnf-tools --bin pvf-tool -- replace PATH_TO_SCRIPT_PVF ui/test/testbutton.ui edited.ui output.pvf
cargo run -p dnf-tools --bin pvf-tool -- extract PATH_TO_SCRIPT_PVF character/swordman/swordman.chr artifacts/swordman.chr
cargo run -p dnf-tools --bin pvf-tool -- verify PATH_TO_SCRIPT_PVF
cargo run -p dnf-tools --bin pvf-tool -- inventory PATH_TO_SCRIPT_PVF docs/pvf-script/generated
```

`extract` 输出文件的上级目录须存在，已有文件不会被覆盖。文本输出是 UTF-8；精确原始字节通过 `extract` 获取。`info`、`list` 只验证目录，`read`、`extract`、`tokens` 验证所读条目，`verify`、`inventory` 验证全部条目。不支持格式或任何 CRC32 错误都返回非零退出码。

可在命令前指定 `--key-hex HEX`，默认使用同版本参考代码中的 Citris 密钥。所有命令均不修改来源 PVF。

当前二进制 ANI 结果为 78,589 个完整解析、103 个格式诊断。`ani-verify` 会因这些诊断返回 1；`inventory` 负责保存已解析与未支持状态，返回成功不代表全部条目均已支持。详见 [ANI 格式与证据](docs/pvf-script/ani.md)。

## UI 窗口与素材

```text
python tools/ui_resources.py
python tools/configure_ui_font.py
cargo run -p dnf-client -- --ui ui/simpleid/simpleidmylimitpopup.ui
```

打包工具从本机配置来源复制完整 `Script.pvf`、4 份原 TTF，并通过本地 NPK 维护技能将 15 个所需 IMG 重打包成 8 个新 NPK，放到 `dnf-client`。不导出 PVF 条目镜像。运行时直接读取可编辑的 PVF；写入按同一容器格式重建，输出新文件。

用户已授权额外使用本机 Windows 宋体。`configure_ui_font.py` 核对字体内部家族名，将字体副本保存为 `dnf-client/Fonts/SimSun.ttc`，另写 `ui-font.json` 记录来源和 SHA-256；不修改原客户端资源清单。中文使用宋体 12 物理像素（96 DPI 下对应 9 磅）；ASCII 英文、数字和半角标点按字符范围优先使用原包 Dotum 的 11 像素点阵，其余缺字也可查找原包 Dotum。全部关闭抗锯齿。已有旧字体配置时显式执行 `python tools/configure_ui_font.py --update-profile` 更新范围配置，字体正文不会被覆盖。迁移整个 `dnf-client/` 后无需重新执行字体配置，运行时不访问系统字体。其他平台首次配置可显式传入已授权的 `--source /path/to/simsun.ttc`。

当前十五种 PVF 工厂记录都有具名参数、绘制和输入接口，来源 14 个 UI、120 个控件全部解析并绘制。单选组、下拉框、列表、编辑和 UI 动画经过 Python 回放验证；原生 Tab / TabGroup 另有代码创建封装。**十五种工厂不是全部原生控件**，CNFrame、CNMenu、CNTextBox、CNWindow、CNMultiLineEdit、CNButtonList 等仍待独立完整封装。接口和验收边界见 [UI 控件用法](docs/resources/ui-controls.md)、[原生控件清单](docs/resources/ui-native-controls.md)、[UI 格式](docs/pvf-script/ui.md) 和 [字体证据](docs/resources/ui-fonts.md)。

Windows 和 Linux 的预览窗口默认客户区与画布的物理像素一致，跨屏时保留物理尺寸。macOS 按点设置窗口尺寸。所有平台放大时只使用整数倍并居中留边，鼠标命中和输入法位置使用同一视口。

Windows 可用 `.venv/Scripts/python -X utf8 -m unittest discover -s tests -p test_ui_presentation.py -v` 核对实际客户区全部像素、整数放大和模拟 DPI 通知。测试短暂创建独立项目窗口，不修改屏幕设置，不操作鼠标和键盘。

代码创建的编辑框可复用 [CNEdit 三段背景](docs/resources/ui-edit-skin.md)，普通 PVF 编辑框仍保留单张背景图和透明背景的原参数语义。编辑输入中当前字体无法绘制的字符按用户指定规则静默忽略，覆盖键入、粘贴和输入法预编辑，不使用系统字体回退。

Windows 上的 NPC 对话使用 MSungPRC-Xbold。首次准备时执行 `python tools/configure_ui_font.py --npc-dialog "C:\Fonts\MSungPRC-Xbold.otf"`，路径换成本机已授权的文件位置。其他平台使用系统默认界面字体及中文回退字体，无需此 OTF 和 `npc-dialog-font.json`。普通界面仍需按上文配置宋体。字号与行距见[对话框字体](docs/resources/ui-fonts.md#npc-对话框)。

## macOS

本次在 Apple M3 上使用 Rust 1.100.1 验证。在项目根目录执行 `rustup update stable` 和 `cargo build --locked -p dnf-client -p dnf-server --bins`。在 VS Code 选择「DNF：客户端 + 服务端」按 F5，或在终端执行 `python3 -X utf8 tools/start_dnf.py --console`。已有服务端时使用「DNF：客户端」。macOS 启动配置保留已运行的进程，端口占用时联合启动会停止并报告错误。

| 操作 | 快捷键 |
| --- | --- |
| 切换全屏，保留游戏内显示设置 | ⌃⌘F |
| 最小化、关闭窗口 | ⌘M、⌘W |
| 输入框全选、复制、剪切、粘贴 | ⌘A、⌘C、⌘X、⌘V |
| 跳到文本首尾、按单词移动 | ⌘← / →、⌥← / →，按住 ⇧ 可扩展选区 |
| 使用功能键 | 顶排默认控制亮度和音量时按住 Fn 再按对应键，例如 Fn + F2 |

游戏按原物理键位操作，Option 对应 Alt。Command 组合键先交给窗口和编辑框处理。触控板按点累计滚动距离。854×480 的宽屏画布在 2 倍 Retina 屏上默认显示为 1708×960 物理像素。前台客户端从登录、注册、选频道、选角、建角到城镇和副本统一使用当前的垂直同步设置。首次登录前使用默认值，连接后载入账号设置。关闭垂直同步时，Metal 在支持的设备上直接绘制到 IOSurface 共享纹理，由 Core Animation 呈现，日志显示 `present=IOSurface`。开启垂直同步、单独预览 UI 或窗口失焦时使用常规 Metal 交换链。

构建后可用以下命令验证离屏渲染、隐藏窗口及显式启用 Metal 的行为。隐藏窗口只加载指定 UI。由于 wgpu 跳过被遮挡的 macOS 窗口，测试用独立的 `CAMetalLayer` 按隐藏窗口实际像素尺寸逐帧提交，比较读回的逻辑画布。入口页面、教学副本和 40 怪四属性实时战斗的独立测试及性能记录见 [macOS 的 Metal 验证](Render.md#macos-的-metal-验证)。

```sh
DNF_TEST_GPU=1 DNF_RENDERER=metal PYTHONPATH=tests .venv/bin/python -m unittest -v test_gpu_renderer.GpuRenderer.test_shader_and_effects test_gpu_renderer.GpuRenderer.test_window
```

## 窗口渲染

macOS 窗口默认使用 Metal，首次初始化失败时回退到软件绘制。要手动使用软件模式，可运行 `DNF_RENDERER=software python3 tools/start_dnf.py --client-only`。Windows 和 Linux 窗口默认使用软件绘制。启动时加 `--gpu` 强制使用硬件，优先于软件模式。切换绘制方式需要重新启动客户端。日志中的 `renderer=` 和 `adapter=` 记录实际后端和硬件设备。

```powershell
python -X utf8 tools/start_dnf.py --restart-server --console
python -X utf8 tools/start_dnf.py --restart-server --console --gpu
```

Windows 使用 `--gpu` 时在启动阶段依次尝试 DirectX 12、原生 DirectX 11、Vulkan。Apple 平台选择 Metal，Android 和 Linux 选择 Vulkan。调试时可同时设置 `DNF_RENDERER` 为 `dx12`、`dx11`、`vulkan` 或 `metal`，仅尝试指定接口。强制硬件模式初始化失败或运行时设备丢失会报告错误。离屏导出沿用软件画布。性能对照见 [Render.md](Render.md)。

两种后端共用 Canvas 裁剪、图层顺序、遮挡判断和变化区域。CPU 负责指令整理和纹理解码，GPU 按变化块合成像素并呈现到窗口。可见纹理按需上传，扩容时在显存内复制旧纹理，可回收空间足够或达到设备上限时重新整理。系统内存告警释放可重建的缓存。帧计时中的提交耗时包含队列提交与等待，不能直接解释成显卡执行耗时。指定 `DNF_FRAME_PROFILE_PNG` 时在计时结束后读回逻辑画布。

Windows 硬件验证在项目根目录用 PowerShell 执行。可将 `dx12` 改为 `dx11` 或 `vulkan` 重复测试。

```powershell
cargo build --locked -p dnf-client
$env:DNF_TEST_GPU = "1"
$env:DNF_RENDERER = "dx12"
.venv/Scripts/python -X utf8 tests/test_gpu_renderer.py
Remove-Item Env:DNF_TEST_GPU, Env:DNF_RENDERER
```

## 音效与背景音乐

准备好城镇、地下城和基础音频资源后，执行 `python tools/opening_resources.py` 生成[六职业开场漫画和教学副本资源](docs/resources/opening.md)。

已迁移旧版 `dnf-client/` 的环境在配置 Citris-60 后执行一次 `python tools/premium_resources.py` 重封[契约横幅](docs/pvf-script/contracts.md)，再执行 `python tools/audio_resources.py`。该工具从当前 `Script.pvf` 的城镇地图和已接入的声音标签选择素材，按需重打包 SoundPacks。用 `python tools/audio_resources.py --check` 核对正文。使用 Linux 的 ALSA 后端编译时需安装 ALSA 开发库和 pkg-config。

普通窗口使用默认音频设备。角色选择与创建共用一首音乐，进入城镇后按 MAP 的 `[sound]` 切换音乐和环境声。控件交互与已有动作声音走音效通道。离屏回放和隐藏窗口测试不播放声音。原版调用、资源范围、音量和测试见[音效与背景音乐](docs/resources/audio.md)。

## VS Code 运行和调试面板（Windows）

使用 VS Code 打开项目根目录，按 `Ctrl+Shift+D` 进入“运行和调试”，在顶部下拉框选择：

- `DNF：打击反馈测试（本地）`：选择六职业之一，控制角色攻击同职业目标。底部 HUD 显示等级、HP、MP 和两排技能栏，支持查看技能说明、拖动换位和右键封印指令。无需服务端，不读取或改写账号角色。
- `DNF：基础动作测试（本地）`：直接打开可操作的初始鬼剑士，无需启动服务端。用于本轮六项操作验证，不读取或改写账号角色；地图沿用赛利亚房间，正式城镇仍走城镇对象。
- `DNF：客户端 + 服务端`：点击绿色启动按钮或按 `F5`，先构建两端并启动服务端；收到实际监听成功的输出后，再打开客户端登录页。
- `DNF：客户端`：连接已经运行的服务端，单独启动客户端窗口。
- `DNF：服务端` 单独启动服务端，日志显示在本次启动的集成终端。

开发版双开时，两端都用普通客户端。在进攻方聊天框输入 `//ping 40`，仅在决斗对战期间给本机入站对等数据报增加 40 毫秒延迟。输入 `//ping 0` 关闭。详见[实机验证扯技](docs/pvf-script/pvp.md#实机验证扯技)及[原版与参考服命令清单](docs/resources/gm-commands.md)。

**仅供开发阶段使用的建角物品种子**已在 F5「DNF：服务端」中启用。使用这项配置启动后，选择「DNF：客户端」连接。「DNF：客户端 + 服务端」在 Windows 上会重启服务端，当前未传入 `--dev-seed-items`，因此不会发放种子。命令行启动默认关闭，构建后运行 `python -X utf8 tools/start_dnf.py --dev-seed-items` 可带种子联合启动。

开启后仅给新角色发放本职业的 29 或 30 件装扮（含一级可穿的初始技能加成上衣）和 8 种匹配徽章。移除参数并重启即可停止发放，已经入库的物品仍保留。详见[开发阶段建角种子](docs/pvf-script/equipment.md#开发阶段建角种子)。

F5 的「DNF：服务端」和「DNF：客户端 + 服务端」都启用 `--console`。在 VS Code 底部选择「终端」，切到打印了 `listening` 的服务端终端。输入 `help` 查看命令。角色进入城镇后可输入 `exp 角色名 10000`。调试控制台不会将输入发送到服务端。

五项游戏配置通过 VS Code 内置的 `node-terminal` 启动终端命令，在“运行和调试”面板选择后按 F5 即可构建并运行 Rust 程序；不依赖 C/C++ 扩展，也不提供 Rust 断点调试。构建默认使用 `target/debug`，不启用验证用 `probe` 功能，资源与默认数据库均相对于项目根目录读取。迁移时仍需保留完整 `dnf-client/`。

Windows 的 F5 客户端入口在构建后，经 `tools/start_dnf.py` 将 EXE 和已有 PDB 复制到本次独占的 `artifacts/client-launch/` 子目录运行，退出后清理该副本。这样可同时打开多个客户端，已有窗口不会锁住 `target/debug/dnf-client.exe` 而阻止下次构建。独立客户端命令为 `python -X utf8 tools/start_dnf.py --client-only`；附加参数放在 `--` 后，例如 `--client-only -- --action-test --job 0`。直接执行 `cargo run` 仍会运行构建目录中的 EXE；已有此类窗口时，首次改用 F5 前需先关闭它们。

Windows 上的“DNF：服务端”和“DNF：客户端 + 服务端”在构建成功后通过 `python -X utf8 tools/start_dnf.py --restart-server` 重启本工作区的调试服务。入口仅使用 Python 标准库，兼容 PowerShell 组策略要求脚本签名的 Windows 环境，无需更改执行策略。单独启动服务端时增加 `--server-only`。两种入口都从 `artifacts/server-launch/` 下的独占目录运行服务端副本，登记进程号并在退出时清理，避免下次 F5 构建时锁住服务端程序。

脚本从 `dnf-server --print-default-listen` 读取默认地址，当前为 `127.0.0.1:18002`。Windows 下重启前会核对回环地址、端口和监听进程。仅当程序路径为本工作区的 `target/debug/dnf-server.exe`，或属于本工作区的服务端运行副本且进程号与登记一致时，脚本才会结束旧进程，已有连接随之断开。其他程序或其他目录的同名服务占用端口时启动失败，原进程保留。仅启动客户端不会重启服务端。若旧版本还在直接运行构建目录里的服务端，首次重新构建前需先退出该实例。

联合启动等待本次 Rust 服务端的 `listening` 输出，再把实际监听地址传给客户端。服务端启动失败时不会打开客户端。关闭客户端后会清理本次创建的服务端。直接使用 `cargo run -p dnf-server` 仍遵循普通端口绑定行为。

更新角色同步协议后需重新构建并重启服务端；单独启动 `DNF：客户端` 会继续连接当前端口上的已有实例。旧服务端缺少角色详情通知时，客户端会显示既有连接提示，控制台会记录需要更新并重启服务端的诊断。

基础动作测试按键：方向键移动；快速双击并按住左/右方向键奔跑；`C` 跳跃；`X` 普通攻击，连续按可接段；空中 `X` 跳跃攻击；`Z` 上挑；奔跑中 `X` 冲刺攻击。`F2` 重建测试角色并恢复初始位置、MP 和冷却；`Esc` 退出。失焦会清除按住状态。界面不加入自定义说明文字。

当前原始初始角色已学习后跳，因此 `↓+C`（包括左下/右下奔跑时按 C）按原指令执行后跳，消耗 1 MP；其余方向的 C 走普通跳跃。

命令行可用 `cargo run -p dnf-client -- --action-test`。该入口接通实际输入、物理、动作状态、攻击资料、MP、冷却、上挑特效及部分动作声音。当前没有敌人、命中伤害展示或在线动作同步。资源重建使用 `python tools/character_resources.py --refresh-manifests`，只选择所需 IMG 重打包，不改动来源客户端。

[元素属性攻击的命中特效与流光星陨刀验证](docs/resources/elemental-hit.md)包含新增资源包的生成命令、离屏测试和群怪绘制对照。

双角色打击验证使用 `cargo run --locked -p dnf-client --bin dnf-client -- --hit-test`。按键沿用基础动作测试，`F2` 同时重建两个角色并恢复默认槽位和指令。主体和武器附加 ANI 的当前攻击框经过真实碰撞、命中去重和通知正文消费者。两个角色的动作声音按对象分组，完整命中音效与在线战斗仍未接入。原版地址、自动化回放与验收边界见[角色打击反馈](docs/resources/hit-feedback.md)。

## 聊天与服务端系统消息

开发版本机频道进入城镇后，按 Enter 输入 `//level 60`、`//item 3037 5` 等命令。所有职业共用同一权限。默认使用回环地址，macOS 项目启动器使用局域网入口时，仅运行服务端的这台电脑能发服务端 GM 指令。见[聊天框 GM 命令使用手册](docs/gm-commands-guide.md)。

进入赛利亚房间后，服务端会为本次选角发送一次开发提示。在城镇或副本按 Enter 打开聊天输入框，再按 Enter 发送，Esc 取消。组队后可点击输入框左侧按钮或按 Tab 切换附近和队伍。也可在正文前输入 `/a ` 或 `/p `。未接入的聊天频道指令会保留在输入框中。两次尝试至少间隔 100 毫秒，重复上一条正文需等 1 秒。场景内发言者头顶显示 3 秒气泡。入队、退队等通知可按页签在“系统”下的“组队相关”中筛选。详见[聊天输入框](docs/resources/chatting.md#聊天输入框)。

在单独的终端运行 `cargo run -p dnf-server -- --console`，看到 `listening` 后输入 `help` 查看命令。用 `player 角色名 正文` 单发，`party 队伍编号 正文` 或 `party-of 队员名 正文` 发给整队，`channel 正文` 发给默认频道所有已入场角色，`channel-id 10 正文` 发给第 10 频道。服务端从本地标准输入读取命令，客户端在左上角通知栏显示正文。收件范围、长度限制和验证方法见[系统消息](docs/resources/chatting.md#服务端系统消息)。

## 角色经验和升级

在已启用 `--console` 的服务端输入 `exp 角色名 1000`，给当前频道的城镇在线角色增加 1000 点经验。新角色从 1 级升到 2 级时得到 30 SP。未升级不发 SP，跨级逐级累加，60 级封顶。队友可收到升级提示，同频道城镇玩家收到等级和状态更新。本人及同一区域内能看到该角色的玩家会看到升级特效。详见[经验、等级和 SP](docs/resources/experience.md)。

## 目录

角色选择与创建入口已接入真实 Rust 角色服务，已开放[六个初始职业](docs/resources/jobs.md)。登录后可在[游戏频道](docs/resources/channels.md)中选择 ch01.洛兰 或 ch10.格兰之森 A，选角页和城镇系统菜单可换线。已准备 UI 素材后，依次执行 `python tools/character_resources.py`、[`python tools/career_resources.py`](docs/resources/career.md)、`python tools/channel_resources.py`、`python tools/town_resources.py`、`python tools/game_ui_resources.py`、`python tools/skill_quickslot_resources.py`、`python tools/option_resources.py`、[`python tools/skill_cutscene_resources.py`](docs/resources/skill-cutscene.md)、`python tools/navigation_resources.py`、`python tools/avatar_resources.py --pack`、`python tools/item_info_resources.py`、`python tools/audio_resources.py` 和 `python tools/town_area_resources.py`，再分别启动 `cargo run -p dnf-server` 与 `cargo run -p dnf-client`。首次使用请点“注册账号”，注册成功后输入密码登录。新库不预置账号，登录不会创建账号。在选角页按 Esc 可返回登录页。详见[账号注册和登录](docs/resources/account.md)。支持角色持久化、创建、删除确认、选择会话，以及服务端确认后进入赛利亚房间场景。角色页面见[角色页面与服务](docs/resources/character-pages.md)；房间素材、入场协议、固定 EXE 链路及场景范围见[赛利亚房间](docs/resources/seria-room.md)。城镇 HUD、I/M 窗口及真实角色数据已接入，具体完成范围和验证入口见[城镇 HUD、物品栏和个人信息入场接入](docs/resources/game-ui-session.md)。[物品悬停](docs/resources/item-hover.md)覆盖普通、装扮、徽章、宠物和快捷物品格，F6 与技能说明共用。[底栏五组菜单和窗口](docs/resources/hud-navigation.md)按当前场景与角色开放。按 Esc 或点击底栏最右侧的菜单按钮可打开[游戏设置和键盘设置](docs/resources/options.md)，按账号保存。[技能快捷栏](docs/resources/skill-quickslot.md)默认上排 QWERTY、下排 ASDFGH，角色可拖动换位，布局由服务端保存。右键点击有操作指令的技能可封印或解除指令，封印后仍能使用快捷键。封印按角色保存在本机 `dnf-client/DNF.cfg`。角色成长、动态属性和 HP/MP 传输见[正式角色会话](docs/resources/character-session-attributes.md)及[会话审阅记录](docs/resources/character-session-review.md)。向下走出房间可以在艾尔文防线移动，从右侧进入洛兰选图。城镇登记范围、过门限制、选图与预览方法见[城镇区域、门和地下城选择](docs/resources/town-areas.md)。城镇中将鼠标移到其他玩家身上，光标变化后左键点击角色发起组队。屏幕顶部显示成员头像和血蓝条，按 `]` 打开队伍信息。队长和队员在同一洛兰入口区域时，可由队长选图，全队进入普通难度首房。详见[城镇组队和多人首房](docs/resources/party.md)。

[决斗场](docs/pvf-script/pvp.md)支持个人战、组队战、擂台和两种生存战。新环境先按下文准备普通地下城和地图资源，然后运行 `python tools/pvp_resources.py`。在城镇功能菜单中点“决斗场”，选择 51、52 或 53 频道。两名玩家可分别创建和加入房间，等其他参战者准备后由房主开始。当前记录胜负，段位经验、胜点及练习对手尚未接入。

单人和组队已接入[普通难度的首房加载](docs/resources/dungeon-maps.md)。艾尔文防线可进洛兰，队伍最低等级达到 2 级时可进洛兰深处。其他地区仍受城镇通关条件限制。准备好以上地图与音频资源后，首次执行 `python tools/dungeon_resources.py`，已有旧版洛兰清单时增加 `--refresh-manifests`。已安装普通地图的环境需运行 `python tools/monster_resources.py` 补充地图怪物、召唤物、[怪物血条](docs/resources/monster-health.md)、命中音、死亡效果和结算图集。已有怪物图集时使用 `python tools/monster_resources.py --refresh-manifests` 补齐[受击和起身动作](docs/resources/dungeon-battle.md#怪物受击与动作速度)脚本摘要。通过 VS Code 的“DNF：客户端 + 服务端”启动。在艾尔文防线选中地下城，再次点击已选气泡、点击“前往地下城”或按空格，经过[格兰之森加载画面](docs/resources/dungeon-transition.md)进入首房。方向键移动，同向连按两次奔跑，X 普攻，C 跳跃，空中按 X 跳攻，Z 使用当前职业的初始指令技能，A、S、D 对应[初始快捷栏](docs/resources/initial-skills.md)的前三个技能槽。清房后站立的角色和队友进入休息动作，按对应方向键过门，靠近地面物品按 X 拾取。击杀最后一名领主后播放慢动作和最后一击，频道确认清场并发放通关经验。看完评分和经验明细后可点击一张免费牌，超时后自动选择空牌。按 Esc 打开系统菜单，再选择角色。单人已验证洛兰、洛兰深处，具体范围和限制见[普通地下城战斗](docs/resources/dungeon-battle.md)。

已备齐其他战斗资源的旧环境如果缺少 `dungeon-monster-objects-resources.json`，执行 `python tools/monster_act_objects.py`，从本地 Citris-60 补齐[斯卡萨的攻击物件和粒子图集](docs/pvf-script/scasa.md)。完整运行 `tools/monster_resources.py` 时会自动执行这一步。

准备好金库、游戏 UI 和物品召唤清单后，运行 `python tools/npc_resources.py` 重封场地、操作菜单、强化机和声音素材。城镇点击 NPC 打开菜单，结算翻牌淡出时可见修理商德利拉。导师支持普通技能学习。已有任务 4414 完成记录的角色可向马琳·基希卡申请区域移动。物品店支持买卖，武器商店中可修理单件或全部装备。凯丽可强化，克伦特可增幅和出售九张设计图。右键设计图制作后，右键卷轴再选背包装备。资料见[场地 NPC 和修理](docs/pvf-script/npc.md)、[强化、增幅和异界气息](docs/pvf-script/upgrade.md)。

准备好频道、普通地下城地图和怪物资源后，运行 `python tools/emblem_resources.py` 和 `python tools/equipment_effect_resources.py`。镶嵌窗口复用频道按钮音，[装备与被动对象](docs/pvf-script/equipment-effects.md)复用地图和怪物图集。已有旧清单时，分别在这两条命令后加上 `--refresh-manifests`。脚本从本地 Citris-60 生成增量包，旧 NPK 保持不变。

城镇联机时，同一频道、同一城镇区域的角色可以互相看到姓名、等级、外观和移动。赛利亚房间只显示自己。用两个客户端分别选择不同角色，向下出门即可在艾尔文防线相遇。详见[城镇内其他玩家的显示与移动](docs/resources/town-presence.md)。

重写项目默认使用独立的 `127.0.0.1:18002`，避开原启动器的 `17002`。角色页及消息弹窗读取 Citris 原始中文编号资源，选角页按频道脚本显示推荐提示。来源、消息窗口公共绘制链和按钮反馈验证见[消息弹窗与启动连接](docs/resources/message-dialog.md)。

- `crates/pvf`：容器原格式读写、编码识别、文本词法识别、二进制 ANI 和 UI 记录解析库。
- `crates/npk`：NPK 目录与按需正文读取、IMG 帧解析和原始像素解压。
- `crates/client` 提供跨平台 UI 窗口、GPU 和软件画布、字体缓存、控件状态及离屏导出。
- `crates/protocol`、`crates/server`：角色线协议、认证、MySQL 角色数据及角色会话。
- `crates/tools`：`pvf-tool`、`npk-tool` 命令行程序。
- `tools/version_manifest.py`：创建或核对版本快照，`--check` 不更新基准。
- `tests`：独立 Python 读取器、测试归档生成器和自动化测试。
- [版本清单](docs/versions/README.md)：来源及 EXE 清理报告的证据范围。
- [PVF 文档](docs/pvf-script/README.md)：支持范围与尚未实现内容。
- [全部文件类型与文本标签](docs/pvf-script/generated/README.md)：从实际归档生成的统计和位置。
- [NPK / IMG 客户端解析器调研](docs/resources/npk-img.md)：固定 EXE 读取链、全部 NPK 索引与 IMG 帧结构调查、像素样本和未解决的来源矛盾。
- [Rust NPK / IMG 读取器](docs/resources/npk-img-rust.md)：接口、命令、支持范围和 Python 独立验证。

当前清单不是脚本语义实现承诺。后续各类型解析器需要逐项补全参数规则、引用关系和客户端消费者证据，再将对应状态更新为已验证。

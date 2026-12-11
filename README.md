# dnf-classic

以本地 Citris 60 客户端为基准，使用 Rust 逐步还原 DNF60，目标为跨平台运行。

目前已建立资源版本清单、Rust workspace、PVF 原格式读写、二进制 ANI 与完整 UI 记录解析、标签清单、NPK / IMG 读取器，以及 UI 窗口、离屏渲染和公共文字样式基础设施。运行时代码使用 Rust；Python 用于素材打包、静态证据和自动化验证。完整游戏运行、其他脚本语义及游戏 ANI 碰撞、声音设备消费者尚未实现；UI 消费者的当前覆盖范围见下文。

## 配置与构建

需要 Rust/Cargo 与 Python 3.11 或更新版本。本次使用 Rust 1.97.1、Cargo 1.97.1、Python 3.13.17 验证，Rust 最低支持版本未单独验证。用 `python tools/configure_sources.py --client 本机Citris-60目录` 登记原客户端安装位置。当前使用的 9 份参考服务端文件已按原版本清单逐字节保存在 `references/Citris60-Server`，默认无需另装服务端；完整服务端调研仍须取得完整来源。也可通过 `--server` 指定另一份参考目录。运行时与验证工具只读来源，NPK 素材维护通过仓库内独立 skill 执行并单独记录版本，不将整个来源 NPK 复制进项目。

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

## 换电脑开发

源码、固定 EXE、正式证据、参考文件和维护工具随 Git 仓库保存。每台电脑自行安装同版本原客户端，**额外只需备份和迁移整个 `dnf-client/`**；`artifacts/`、`target/`、`.venv/`、个人 Codex skill 目录和旧的本机配置均无需迁移。

克隆仓库后，将 `dnf-client/` 放回项目根目录，安装 Rust/Cargo 和 Python，再执行：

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
cargo run -p dnf-client -- --ui ui/simpleid/simpleidmylimitpopup.ui
```

打包工具从本机配置来源复制完整 `Script.pvf`、4 份原 TTF，并通过本地 NPK 维护技能将 15 个所需 IMG 重打包成 8 个新 NPK，放到 `dnf-client`。不导出 PVF 条目镜像。运行时直接读取可编辑的 PVF；写入按同一容器格式重建，输出新文件。

当前十五种 PVF 工厂记录都有具名参数、绘制和输入接口，来源 14 个 UI、120 个控件全部解析并绘制。单选组、下拉框、列表、编辑和 UI 动画经过 Python 回放验证；原生 Tab / TabGroup 另有代码创建封装。**十五种工厂不是全部原生控件**，CNFrame、CNMenu、CNTextBox、CNWindow、CNMultiLineEdit、CNButtonList 等仍待独立完整封装。接口和验收边界见 [UI 控件用法](docs/resources/ui-controls.md)、[原生控件清单](docs/resources/ui-native-controls.md)、[UI 格式](docs/pvf-script/ui.md) 和 [字体证据](docs/resources/ui-fonts.md)。

## 目录

- `crates/pvf`：容器原格式读写、编码识别、文本词法识别、二进制 ANI 和 UI 记录解析库。
- `crates/npk`：NPK 目录与按需正文读取、IMG 帧解析和原始像素解压。
- `crates/client`：跨平台 UI 窗口、软件画布、字体缓存、控件状态及离屏导出。
- `crates/tools`：`pvf-tool`、`npk-tool` 命令行程序。
- `tools/version_manifest.py`：创建或核对版本快照，`--check` 不更新基准。
- `tests`：独立 Python 读取器、测试归档生成器和自动化测试。
- [版本清单](docs/versions/README.md)：来源及 EXE 清理报告的证据范围。
- [PVF 文档](docs/pvf-script/README.md)：支持范围与尚未实现内容。
- [全部文件类型与文本标签](docs/pvf-script/generated/README.md)：从实际归档生成的统计和位置。
- [NPK / IMG 客户端解析器调研](docs/resources/npk-img.md)：固定 EXE 读取链、全部 NPK 索引与 IMG 帧结构调查、像素样本和未解决的来源矛盾。
- [Rust NPK / IMG 读取器](docs/resources/npk-img-rust.md)：接口、命令、支持范围和 Python 独立验证。

当前清单不是脚本语义实现承诺。后续各类型解析器需要逐项补全参数规则、引用关系和客户端消费者证据，再将对应状态更新为已验证。

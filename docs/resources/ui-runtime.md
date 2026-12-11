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

`dnf_client::window::open` 是实际 PVF 和两个示例共享的窗口后端，按当前画布尺寸创建窗口，并据此映射鼠标和输入法候选位置。全控件示例是 800×540，原生页签示例是 400×180；示例中的类型和选择状态标注每帧更新。手工验收步骤见 [UI 控件接口](ui-controls.md)。

画布采用 640×480 逻辑坐标。实际窗口与离屏 PNG 共享 IMG 解码、颜色转换、Alpha 合成、字体及控件绘制。窗口缩放保持比例并居中，鼠标坐标反向变换；命中从后绘制控件开始，禁用或隐藏控件不会接收输入。四态按钮、勾选和单选使用公共路径，不根据控件名称添加技能或窗口特判。Escape 关闭弹出列表或取消预编辑，关闭窗口结束预览。

当前已为十五种 PVF 工厂记录接入绘制消费者，来源 14 个 UI 的 120 个控件均完成加载和绘制，没有 `pending`。公共接口涵盖数字、单行编辑、列表、组合框、垂直滚动、UI 动画及显式三段时间显示。原生 `CNTab` / `CNTabGroup` 另有代码创建封装。十五种工厂并非官方全部控件，原生类覆盖和未完成类型见 [原生控件清单](ui-native-controls.md)；完整用法见 [UI 控件接口](ui-controls.md)。预览空背景只是工具画布，不代表游戏窗口业务已还原。声音路径为通知，声音设备播放和游戏 ANI 碰撞消费者仍未实现。

`--events input.json --screenshot output.png` 或 `--events input.json --inspect` 用于 Python 离屏自动化，支持逻辑坐标、鼠标、滚轮、键盘、输入法预编辑与提交、内存剪贴板、全部控件 setter、动画时钟及原生分组；不控制用户桌面。`--window-smoke` 创建隐藏窗口、提交真实表面并自动退出。所有验证避免 computer-use。

统一检查入口为 `python -X utf8 tools/verify_ui.py`，含固定 EXE 证据再生成比较和 Windows / 已安装 macOS 目标的编译。专项测试：`python -X utf8 -m unittest discover -s tests -p test_ui*.py -v`；原格式写回另运行 `-p test_pvf_write.py`。素材测试验证来源与新包的每个 IMG 正文、编码名称和不解释区域，全部 1,176 帧像素与独立 Python 解码一致。字体测试从 PVF 读取参数，核对宽度、对齐、行数和 RGB 的低位截断，以及非零描边、加粗开关。

## PVF 原格式写回

```powershell
target/debug/pvf-tool.exe replace dnf-client/Script.pvf ui/test/testbutton.ui edited.ui output.pvf
```

只替换已有条目，输出完整归档，见 [PVF 容器](../pvf-script/container.md)。输出不存在才创建；不会覆盖来源客户端或已有目标。这里的“原格式”指相同容器编码和校验契约，不宣称找到了原官方编辑器的写入函数。

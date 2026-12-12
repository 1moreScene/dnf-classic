# UI 控件接口与用法

本页区分 PVF 工厂记录和原生 C++ 控件。固定 EXE 的 `.ui` 工厂识别 15 种类型，这 15 种都已具名封装；原生控件还包括不在该工厂中的类型，不能据此宣称整个官方 UI 库已经完成。原生范围见 [原生控件清单](ui-native-controls.md)。字体已按本次验收保持原样。

## 创建、查找和保存

```rust
use dnf_client::{assets::Assets, font::Font, scene::Scene};
use dnf_pvf::ui::{Control, Document, Parameters, parameters::Button};
use std::path::Path;

let mut assets = Assets::open(Path::new("dnf-client"))?;
let mut font = Font::new(assets.font()?)?;
let mut scene = Scene::new("ui/test/testbutton.ui", &mut assets)?;
let id = scene.id(0)?; // 原文件可以有空名称或重名，序号始终明确。
scene.set_position(id, [20, 40])?;
scene.set_disabled(id, false)?;

let control = Control::new("confirm", [20, 20], Parameters::Button(Button {
    path: "interface/windowcommon.img".into(), frames: [12, 13, 14, 15],
}))?;
let id = scene.add_control(control, &mut assets)?;
let named = scene.find("confirm")?;
assert_eq!(id, named);
```

`find` 对空名称和重名返回错误，`find_all` 返回全部匹配句柄。`ControlId` 属于创建它的场景，序号只追加、不复用；`destroy` 后的访问返回错误。原始声明由 `document()` 只读访问，运行时状态通过 `state()` 读取。setter 改的是实例状态；保存脚本时显式创建或编辑 `Document`，不会把临时鼠标、预编辑或焦点状态隐式写入 PVF。

`Document::encode()` 保留文档编码和全部原始字符串、整数、附加参数、重复名称及顺序，生成规范记录；注释和空白不逐字节保留。CP949 不能编码的文字明确失败，不插入替代字符。已有 PVF 条目按 [容器写入接口](../pvf-script/container.md) 替换。

```powershell
target/debug/pvf-tool.exe ui-parameters dnf-client/Script.pvf ui/test/testbutton.ui
target/debug/pvf-tool.exe ui-reencode dnf-client/Script.pvf ui/test/testbutton.ui artifacts/testbutton.ui
target/debug/pvf-tool.exe replace dnf-client/Script.pvf ui/test/testbutton.ui artifacts/testbutton.ui artifacts/edited.pvf
```

输出文件必须不存在。`dnf-client` 中仍只有完整 `Script.pvf`，没有提取后的 PVF 脚本目录。

## 十五种工厂记录

各个具名参数的原索引、默认值和 EXE 地址见 [UI 参数文档](../pvf-script/ui.md)。`Parameters` 的每个变体都有实际绘制消费者；真实 PVF 的 120 个实例没有 `pending`。这只说明本版本 `.ui` 工厂记录覆盖，不等于所有原生类或游戏窗口业务覆盖。

| 原类型 | Rust 具名参数 | 使用接口和事件 |
| --- | --- | --- |
| `[button]` | `Parameters::Button(Button)` | 四态帧；鼠标同处释放、Enter/Space 产生 `Clicked` |
| `[image]` | `Image { sprite, effect }` | `set_image`、`set_alpha`；六种原图像效果 |
| `[text]` | `Text(TextStyle)` | `set_text`；宽度、对齐、行数、RGB、加粗和描边 |
| `[animation]` | `Animation { path }` | `play_animation`、`seek_animation`、`advance`；每实例独立时钟 |
| `[numberset]` | `NumberSet` | `set_value`、`set_alpha`；负号、位数限制、补零、间隔、对齐 |
| `[editbox]` | `EditBox` | `set_text`、`set_edit_mode`；选区、光标、输入法、剪贴板 |
| `[vscroll]` | `Scroll { up, down, track, thumb_frame, range_max }` | `set_range`、`set_value`；箭头、滚轮、轨道、滑块拖动 |
| `[checkbox]` | `CheckBox { button, checked }` | `set_checked`；`Checked(bool)` |
| `[radiobutton]` | `RadioButton { path, options, selection }` | `set_selection`；组内互斥、左右键，`Selection(i32)` |
| `[basic button]` | `BasicButton { string_id }` | 根据原编号词条 UTF-16 长度选择公共按钮尺寸 |
| `[basic check box]` | `BasicCheckBox { checked }` | 复用同一勾选路径和公共素材 |
| `[basic combo box]` | `BasicComboBox(ComboBox)` | `set_items`、`set_selection`；编辑和非编辑两种原模式 |
| `[basic list box]` | `BasicListBox(ListBox)` | 条目文字、业务值、可用性；独立选择和滚动值 |
| `[text button]` | `TextButton { button, string_id }` | 按钮与编号文字共用字体和四态路径 |
| `[time]` | `Time { numbers, separator, gap }` | `set_time(id, [a,b,c])` 显示三段数值；原更新函数为空，不自动倒计时 |

`Item { text, value, enabled }` 的 `value` 由调用方解释，不作为选中序号。列表和组合框选中序号允许 `-1` 清空，其他值必须有效且条目可用。隐藏、禁用和销毁会退出焦点、拖动及预编辑状态。改变列表高度后，可见行数统一参与绘制、选中项定位和滚动范围计算。

## 列表与下拉列表的背景

此前把 `Popup.img` 的 63..71 和 93..101 帧当作整个列表及选中行的九块背景，这与固定 EXE 的列表消费者不符，已移除。`[basic list box]` 工厂经 `0x00AD1410 → 0x00B93C20` 创建 `CNComboBoxOpen`，其自身绘制槽 `0x00B93730` 直接返回；它与 `CNComboBoxEx` 均通过 `0x00B93480 → 0x00B93E50` 创建并持有 `CNComboDownList`，实际行绘制共用 `0x00B94B70`。父子注册、成员可见性、更新与销毁记录保留在 [ui-controls-exe.json](../pvf-script/evidence/ui-controls-exe.json)，对应 RTTI 和虚函数表见 [ui-native-exe.json](../pvf-script/evidence/ui-native-exe.json)。

该链使用公共 `WindowCommon.img`：常态行把 118 帧逐列绘制，高亮状态 1/2 使用 119 帧左端、120 帧中心条、121 帧右端；这些原帧高度均为 16。`0x00B946A0` 将第一项设置为相对 `(1,3)`，后续项纵向加 16。背景是实际条目逐行产生，空列表不凭空绘制一个面板。带滚动条时，`0x00B93E50` 先把内部宽度减 8；`0x00B94B70` 按实际溢出恢复 8 或再减 1，并由同一条目坐标导出命中区域。

正文在条目坐标上加 `(5,3)`，黑色阴影加 `(5,4)`；左中右对齐和截断分别使用公共字体测量值，不能把所有文字都放在自制面板的内边距上。默认颜色来自工厂 `0x00AD080F..0x00AD082C` 的四态参数，仍保持正常金色、指向/按下浅黄色及禁用灰色。非编辑组合框的下拉对象以箭头画布高度定位，首行再加 3；箭头本身的 `y+2` 不应再加到整个下拉对象上。

Python 以独立 NPK/IMG 解析和解压取得 118..121 帧，逐像素核对列表常态、高亮、下拉背景和空列表；这些检查证明当前消费者与此固定版本的静态调用和原素材一致。尚未运行原客户端截图逐像素比较字体、业务窗口装饰或系统字体替换，不把这项局部检查表述为整个官方 UI 已完全一致。

## 鼠标、键盘和输入法

窗口和 Python 回放共用 `pointer_move`、`mouse`、`wheel`、`key`、`text_input`、`ime_preedit`、`window_focus`。命中顺序与绘制顺序一致，组合框弹出列表最后绘制；按钮按下后到外部释放不触发。Tab 键按记录顺序寻找可交互对象；这里的键盘 Tab 与原生 `CNTabGroup` 是两件事。

编辑缓冲以完整 Rust 字符保存光标，以 UTF-16 码元计算原容量，因此一个补充平面字符占两个容量单位。正文提交经过容量和像素宽度检查；预编辑只影响显示，确认后由 IME Commit 一次写入。中间选区的预编辑替换显示区域并移动后缀，不覆盖旧字形；确认候选字的 Enter 不提前产生 `Submitted`。失焦、隐藏、禁用或销毁取消预编辑。

`copy_selection` 为公开选区接口，密码模式不提供正文。窗口在 Ctrl/Cmd+C、X、V 时才访问系统剪贴板，剪切先确认写入成功再删除。Python 回放使用显式内存剪贴板，不读写用户剪贴板。Windows 原程序的 IMM32 入口、候选位置和剪贴板链在证据中；Rust 通过 winit 适配各平台，未宣称原 GDI 或系统输入法窗口逐像素等价。

## 动画和事件

每帧由调用方 `advance(milliseconds)`，窗口使用单调时钟推进。第一次显示前不推进懒加载动画；已开始的动画隐藏后仍继续计时。支持 UI 视觉消费者使用的帧图像、位置、延迟、循环、局部重复次数、RGBA、插值、缩放、旋转、翻转、图像效果和裁剪。全零延迟循环有终止保护。`[SET FLAG]`、完成和声音路径通过事件传出；声音设备播放、战斗碰撞、影子及游戏对象消费者仍未接入，不能把 UI 播放等同于完整游戏 ANI 行为。

每帧通过 `drain_events()` 取走 `UiEvent { control, name, kind }`，绑定调用方业务；控件不自行发送联机数据。事件包括点击、勾选、选择、正文变更、提交、数值变更、焦点、动画完成、动画标记和声音路径。预览器会消费通知，避免长期运行积压。

## 可运行示例与验证

先打开可交互窗口，两个示例与 PVF 预览复用同一窗口、鼠标、键盘、IME 和剪贴板后端：

```powershell
cargo run -p dnf-client --example all_controls -- --interactive
cargo run -p dnf-client --example native_tabs -- --interactive
```

第一条展示全部十五种工厂类型及名称：点击 radiobutton 三项中的不同项，界面 `selected` 应在 0/1/2 之间变化且只选中一项；展开 basic combo box，选择 First/Second 后关闭弹层，Disabled 不可选；点击 editbox 测试键盘、选区、复制粘贴和输入法提交；vscroll 可用箭头及拖动改变位置；animation 应持续播放。数字组和 time 是显示控件，不会因点击改变数值，time 也不会自动倒计时。

第二条启动时为 A 页，点击 Tab B/A 切换内容，`Selected tab` 同步变为 1/0。两页分别输入文字后切换，应保留各自正文；输入法尚未提交的预编辑在离开当前页时取消。两个窗口都通过关闭按钮退出。交互模式不会注入测试鼠标事件，也不自动切页。

原 PVF `ui/test/testbutton.ui` 把多种控件放在重叠坐标，不能直接作为全部控件手工布局验收；这里的展示场景专门使用可区分的位置。

生成静态截图以及运行自动化仍使用：

```powershell
cargo run -p dnf-client --example all_controls -- artifacts/ui-controls-new.png
cargo run -p dnf-client --example all_controls -- artifacts/ui-radio-c-new.png 2
.venv/Scripts/python.exe -X utf8 tools/verify_ui.py
```

示例的每个工厂类型均有名称标注。单选组使用原 `ui/test/testbutton.ui` 指定的 `interface/chatting/Chatting2.img` 18/19/20 帧，原素材本身是矩形按钮，单选语义由组内唯一的 `selection` 表达；不能凭外形是否圆形判定是否实现。第二条命令将三项组的选择设为 C。

数字组和 time 示例使用原 `interface/pvptimecount.img` 的真实数字与分隔符。其数字帧从 0 开始，因此示例 `first_frame=-1`，数字值仍按 `first_frame+1..10` 取帧；该图片没有负号，只用于非负值示例。新增 IMG 独立选取到 7,960 字节 NPK，来源、字节摘要和保留条目见 [新增素材记录](ui-native-assets.json)。页签复用现有 WindowCommon，不携带本版本已停用的 InventoryTab 图片。

自动化核对原 UI 全部记录、原 NPK 全部打包帧、十五种具名构造器及重编码、六种图像混合因子、单选互斥、下拉按钮与完整边框、列表滚动、输入法和编辑、动画时序、原生 TabGroup、生命周期以及原格式 PVF 写回。没有使用 computer-use 操作用户桌面。

自动化还使用 `--window-smoke` 为两个交互示例创建隐藏窗口、呈现真实表面并退出；此项验证入口和呈现路径，不代替人工实际输入法及系统剪贴板验收。

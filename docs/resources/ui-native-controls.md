# 原生 UI 控件清单

分析对象仍是 `raw-exe/DNF.exe`，SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。该文件不是已验证的原版发行 EXE。这里记录固定版本静态证据，不以类名字符串代替功能实现证据。

`tools/ui_native_evidence.py` 从 RTTI 的完整对象定位器、类继承描述符、基类数组及虚函数表取得 21 个 `nengine::IControl` 类或派生类记录，其中一个是 `IControl` 本身。完整地址见 [ui-native-exe.json](../pvf-script/evidence/ui-native-exe.json)。清单不包含未留 RTTI 的类，也不是所有游戏业务窗口的完整枚举。

## Tab 与 TabGroup

**该 EXE 明确存在 `nengine::CNTab` 和 `nengine::CNTabGroup`。** `.ui` 工厂没有相应字符串，不代表官方没有这些控件，也不能向解析器补造 `[tab group]` 标签。

| 环节 | 固定地址与证据 |
| --- | --- |
| `CNTab` 类型 | TypeDescriptor `0x0102CF88`，虚函数表 `0x00EAE19C`，继承 `CNButton` |
| `CNTabGroup` 类型 | TypeDescriptor `0x0102CFA4`，虚函数表 `0x00EAE1D0`，继承 `IControl` |
| 构造 | `0x00967F30` 页签构造、`0x009680A0` 分组构造；`0x0096507C` 是实际分组构造调用 |
| 数据 | 分组 `+0x74..+0x78` 页签指针数组，`+0x80` 当前选择；页签 `+0x89` 选中标志 |
| 成员显示 | `0x00BC1630` 隐藏时保存每个成员可见标志，显示时恢复 |
| 更新与切换 | `0x00BC16B0` 读取公共按钮激活状态；`0x00BC1880` 设置选择并遍历页签 |
| 绘制 | `0x00BC12F0` 使用按钮各状态图像和公共文字；分组绘制槽 `0x00BC16A0` 为空 |
| 位置及可见性 | `0x00BC1790` 相对首项移动；`0x00BC18E0` 控制分组显示 |
| 销毁 | `0x00BC19D0` 释放分组所持页签，`0x00968020` 释放页签绑定数组 |

Rust 接口在 `dnf_client::tabs`：

```rust
use dnf_client::tabs::Tab;
let group = scene.add_tab_group(vec![
    Tab { button: scene.find("tab-a")?, controls: vec![scene.find("page-a")?] },
    Tab { button: scene.find("tab-b")?, controls: vec![scene.find("page-b")?] },
])?;
scene.select_tab(group, 1)?;
scene.set_tab_group_visible(group, true)?;
scene.move_tab_group(group, [100, 40])?;
```

页签按钮复用已创建按钮的四态图片及点击/键盘路径；每页保存其成员可见性，组内切换保持互斥，旧页输入立即取消。没有改变 PVF 工厂类型集合。Rust 分组拥有页签按钮，必须通过 `destroy_tab_group` 统一释放；页面控件归场景持有，分组销毁时恢复调用方可见设置。这是明确的 Rust 所有权约定，未把它宣称为原程序所有父窗口的释放顺序。

## 其他原生类型的当前范围

| RTTI 类名 | 当前范围 |
| --- | --- |
| `IControl` | 公共状态、句柄、焦点、输入和生命周期 |
| `CNButton`、`CNCheckBox`、`CNRadioButton` | 已接入相应工厂和公共控件 |
| `CNEdit` | 单行编辑、UTF-16 容量、选区、输入法和剪贴板 |
| `CNComboBoxEx`、`CNComboBoxOpen`、`CNComboDownList` | 已接入组合框、展开列表及列表公共路径；游戏业务另行绑定 |
| `CNScroll`、`CNVScroll`、`CNSlider`、`CNVSlider` | 垂直滚动公共范围、轨道、滑块和捕获；不据此虚构水平滚动类型 |
| `CNTab`、`CNTabGroup` | 本次新增代码创建和分组封装 |
| `CNEditPassword` | 公共编辑器已有密码模式；专有构造链尚未完整复核 |
| `CNFrame`、`CNMenu`、`CNTextBox`、`CNWindow`、`CNMultiLineEdit`、`CNButtonList` | RTTI 存在性和虚函数表已固定；独立完整封装与行为验证尚未完成 |

因此，十五种 PVF 工厂记录的解析和消费者可以单独验收；“所有官方 UI 控件”仍有上述原生类型待完成，不能用 120/120 条目绘制通过代替这项验收。


## 本版本页签示例素材

用户已确认 `InventoryTab.img` 是本版本不再实际使用的旧素材，本次从示例和新增包中移除。固定 EXE 的 `0x0098F49E–0x0098F4A5` 将预载图像 70（WindowCommon）保存至窗口 `+0x68`；`0x00963EDD–0x00963EEA` 及随后构造从该字段取得 相同的 29/30/31 帧。示例采用这条已复核的公共资源链，不再按残留文件名选图。静态构造引用不能单独证明某个业务窗口在当前游戏流程实际可达，尚未运行原客户端作该项验证。

此构造点的布局也有明确证据：`0x00963F12/0x00963F1D` 将第一页签放在父窗口 `(x+2,y+15)`，`0x00963FC3/0x00963FCE` 将第二页签放在 `(x+61,y+15)`，均调用公共定位函数 `0x00BC9630`。`0x0098EA30/0x0098EA40` 从父控件的 `+0x14/+0x18` 读取坐标。相邻步进为 59 像素，而本版 WindowCommon 29/30/31 帧逻辑宽度为 60 像素，因此两个逻辑画布重叠 1 像素。此前示例自行使用 x=30/120，额外留下了 30 像素空隙；现按该构造点改为 x=30/89，并保留相同公共输入路径。

这项布局来自具体调用方，不是 `CNTabGroup` 自动等距排列规则，也没有证明所有业务窗口必须使用同一宽度或间距。正式证据增加了完整的第二页签定位、坐标读取辅助函数和公共定位函数；没有修改素材或向公共分组强加固定间距。

```powershell
cargo run -p dnf-client --example native_tabs -- --interactive
cargo run -p dnf-client --example native_tabs -- artifacts/ui-native-tabs-new.png
```

交互窗口启动时为 A 页，由用户点击页签切换并输入各页文字；截图模式通过公共鼠标输入自动从 A 页切换到 B 页，并输出切换前后的全部状态和事件。两种模式复用相同控件和窗口后端。

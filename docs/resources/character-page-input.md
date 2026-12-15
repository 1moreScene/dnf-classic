# 创建页滚动与删除角色

创建角色的职业说明使用公共 `[vscroll]`，正文区域把滚轮交给同一个滚动控件。页面原先只登记滚动条自身命中，鼠标位于说明正文时没有滚轮接收者；滚动数值变化又会重建页面，只继承指针位置，导致滑块捕获丢失。现在复用 `Scene::register_scroll_region` 和 `Scene::inherit_window_input`，同一页面按控件名称续接捕获。创建说明和角色名册都保留持续拖动；松键、失焦、换页和打开模态窗口时沿用公共捕获生命周期。轨道、滑块和箭头统一采用来源图的九像素宽度，悬停使用第 21 帧。

## 固定版本与调用链

本机 `raw-exe/DNF.exe` SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`，映像基址 `0x00400000`。复用原[角色页面证据](evidence/character-pages-exe.json)、[公共控件证据](../pvf-script/evidence/ui-controls-exe.json)和[编辑框皮肤证据](../pvf-script/evidence/ui-edit-skin-exe.json)，补充[机器记录](evidence/character-page-input-exe.json)及[逐指令记录](evidence/character-page-input-exe.txt)。

| 环节 | 原地址与数据流 |
| --- | --- |
| 删除入口 | `0xB14394…0xB143F9` 检查已选角色及页面状态，向窗口 46 传入 `0xB30C10` 的姓名与名册序号。RTTI 为 `CNRDCharacterDeleteConfirmWindow`，虚表 `0xEAFDEC`。 |
| 创建与释放 | `0x9961C0 → 0x994CF0` 创建窗口，`0x9A35C0` 初始化姓名、序号和子控件；`0x9A30A0` 释放 CNEdit。 |
| 公共窗口与正文 | `0x9A34D0` 设置正文宽 200，使用公共短按钮。`0x9A3610` 组合词条 917、两个换行和词条 7620，`0xBC3060 → 0xBC3310` 登记词条 7621 的红色关键词。窗口为 18 列、正文行数加 6 行，主体尺寸沿用 `0x98FDE0/0x98FE10` 的 12×13 单元。 |
| 定位和绘制 | `0x9A36DE…0x9A3737` 以鼠标为锚：横坐标减 125，纵坐标加 31 再减主体高，并把主体限制在 640×480 内。`0x9A30F0` 在正文上方显示保存的姓名，居中绘制已有 `interface/popup02.img` 第 79 帧；CNEdit 内缩五像素，容量 10 个 UTF-16 单元、正文宽 124，COLORREF `0xFFABE3FF`。 |
| 确认门 | `0x9A3370…0x9A33AC` 比较完整已提交正文与词条 7621，匹配后才激活确认。`0x9A33AC…0x9A3497` 消费 CNEdit 提交沿。预编辑不能提交删除。 |
| 请求与关闭 | `0x9A3282…0x9A332B`、`0x9A33D2…0x9A3477` 重新比较当前名册的姓名与打开窗口时保存的姓名；匹配才发送 `DELETE_CHARACTER = 6`、一个字节的名册序号、完整角色名。发送后关闭窗口并设置页面 `+0x13C` 等待标记；名册变化时只关闭旧确认。 |
| 应答 | 命令跳表中的 6 指向 `0x41104C`。先调用 `0x40FAB0` 清除等待；成功显示 688“删除角色成功”。失败 19、22、40、36、116、132 分别显示 690、692、693、25005、7550、13010；失败 2、21 只记录日志，分别读取 689、691。 |
| 名册与对象 | USERINFO 子类型 2 经 `0x423C7C → 0xB12CB0` 释放旧名册和预览，重新消费服务器资料。`0xB11EC0` 切换选中项时关闭删除窗口，`0xB13290` 退出页面时清理对象及等待状态。 |

运行时使用已有 `WindowCommon.img`、`Popup02.img` 和原中文编号词条，没有新增或重新打包素材。`dialog::frame_at` 与其他消息框共用窗口部件；编辑框颜色和正文关键词颜色分别通过公共编辑及文字绘制入口设置。新打开的确认框必须显式清空编辑正文，不能把编辑参数的占位编号 0 当成默认输入。

服务端继续按本机会话的名册序号映射重新验证账号归属、角色名及角色租约，在 SQLite 事务中删除并推送新名册。客户端收到服务端新名册后才移除角色，不在发送时改动本地列表。参考来源为本机 `Citris60-Server` 的 `CharacterHandlers.cs` 和 `CharacterStore.Delete.cs`，摘要在机器记录中。

## 验证与范围

```text
cargo build -p dnf-client -p dnf-server --offline
.venv/Scripts/python -X utf8 tools/character_page_input_evidence.py --check
.venv/Scripts/python -X utf8 -m unittest discover -s tests -p test_character_delete_exe.py -v
.venv/Scripts/python -X utf8 -m unittest discover -s tests -p test_characters.py -v
```

Python 自动化经过真实客户端离屏输入，检查说明正文滚轮、区域外滚轮、跨多次重绘拖动、越界往返、松键停止、模态隔离、切换职业归零及名册拖动。删除验证覆盖空输入、错误确认词、输入法预编辑、取消、关闭、正确确认、绑定第二个角色、数据库结果、服务端租约拒绝及成功通知。

`reference_character_delete_exe.py` 在隔离 x86 内存执行 `0x9A3250` 的原条件跳转、确认词比较门、姓名复核、请求参数压栈，以及 `0x41104C` 的应答分支和 `0x40FAB0` 的等待清理。只替换 CRT 比较、文本读取、网络发送和窗口管理边界，不连接官方进程。它验证普通点击与 CNEdit 提交两条路径、名册姓名变化，以及成功和八种失败的消息/日志分流。

这些证据只适用于本机固定版本。未运行官方客户端，也没有进行完整窗口、字体光栅及平台 IME 的官方动态验收。参考服务端还涉及公会、拍卖及邮件等检查，本次未增加项目尚未支持的系统，不把这些前置机制视作已完成。

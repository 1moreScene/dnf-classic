# 城镇 HUD、物品栏和个人信息入场接入

`CharacterFlow` 现在在实际城镇页面挂载 `CNRDBaseInterface`，并通过原 I/M 入口打开 `CNRDItemInventoryWindow` 与 `CNRDNewMyInfoPopUpWindow`。离屏角色回放与桌面窗口使用同一控制器和公共 `Scene`。平台字母键会送达页面控制器；文字编辑期间先保留编辑框和输入法所有权，按住 I/M 的系统重复事件不反复切换窗口。

本页是[窗口分层及关闭](game-window-management.md)之后的入场接入阶段，不代表全部 HUD 或背包操作完成。

左上角的 [CNRDChatting 通知栏](chatting.md)由会话持有，城镇和副本共用分页历史、账号过滤配置和[聊天输入框](chatting.md#聊天输入框)。

城镇基础鼠标现复用原 `CNRDCursor`，包括普通/左键按下样式、最上层绘制、空闲隐藏与常驻窗口条件，来源及验证见 [CNRDCursor 基础鼠标](game-cursor.md)。

## HUD 等级与窗口呈现

`0x00A547CE..0x00A54805` 先度量 `Lv.%d`，在 x=20 起的 37 像素区域内居中，原文字坐标 y=467；字体上下文沿用原描边。物品栏顶部三项和物品分类页分别使用公共 `CNTabGroup`，初次打开均选中首项；装扮入口切换至常驻窗口 1，详见[装备与装扮](../pvf-script/equipment.md)，宠物入口继续禁用，不以普通按钮的悬停态代替选中态。

个人信息的 `0x00A0A913..0x00A0A964` 在背景与前景之间调用 `CNRDVirtualCharacter` 的虚表 +1C8（`0x004B13E0`）。它将人物裁剪在窗口原点加 `[87,41,100,81]` 的矩形内，使用 CHR `[waiting motion]` 及当前装备 LAY；不是城镇 Rest，也不按图像大小缩放人物。人物原点取矩形中心加 `0x004B420C..0x004B42A3` 的职业偏移。共享 `AppearanceMotion` 负责同一装备外观组合，窗口实例拥有独立名称和播放器；`Scene::set_clip` 与 `Canvas::intersect_clip` 负责图片、ANI 帧和窗口边界的裁剪交集，拖动时随控件移动。

`4B1460..4B1465` 传给 `AD89C0` 的末参数为显式帧号零。`AD8A4E..AD8A89` 按该参数从 `+60` 帧数组以 `8C` 步距取帧，并将同一帧号递归传给装备层；不会按经过时间选择帧。因此个人信息画像固定各层第零帧，复用 `Scene::seek_animation` 和 `Scene::play_animation` 保持静止。此前接成自动播放是接入错误。新增真实会话回归推进时间、关闭重开并逐像素比较画像区域，同时确认城镇人物仍在播放。

`GameUi::mount` 同时挂载既有 `appearance-resources.json`，使窗口独立入口和角色主流程具备同一份预览素材依赖。`Assets::mount` 对已成功挂载的同一清单按摘要复用；运行时清单改变及不同清单的同名 IMG 覆盖仍报错。本轮复用其中已经重打包的完整 IMG，不另复制来源 NPK。

姓名行保留原 `Lv.%2d %s` 格式。右侧 `0x00A0AB98..0x00A0AC0D` 的 `[%s]` 职业名称在 `[x+173,y+109]` 起的 89 像素区域内右对齐。名称读取当前职业 CHR 的 `[growtype name]`，按 `string.lst` 的表编号解析，再使用同一 Citris StringPack 的本地中文词条；创建角色名称也复用该解析入口，不写死“鬼剑士”。

可复核指令与资源摘要见 [game-ui-presentation-exe.json](evidence/game-ui-presentation-exe.json)，生成工具为 `tools/game_ui_presentation_evidence.py`。`tests/test_game_ui_presentation.py` 在隔离 CPU 中执行原等级坐标和六职业预览入口，图形设备边界只记录参数；真实会话测试另比较隐藏预览前后的像素，变化必须完整落在原矩形内。当前官方界面的观察截图保存在 `artifacts/game-ui-corrections/native-before.png`，观察没有改写原客户端内存。

## 来源和同步顺序

原 EXE SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。[机器记录](evidence/game-ui-session-exe.json)与[指令正文](evidence/game-ui-session-exe.txt)保留原接收入口、属性装载及渲染消费者，并记录所复用证据、PVF 和完整本地 Citris60-Server 参考文件摘要。生成命令为：

```powershell
.venv\Scripts\python.exe tools/game_ui_session_evidence.py --server D:/BaiduNetdiskDownload/Citris60-Server-src-20261206/Citris60-Server/src/Citris60.Server
```

参考 `Handlers/Core/CharacterHandlers.cs` 的选择成功流程，当前选择回应后依次下发 NOTI 13 的空间 0/1/2/7、USERINFO 子类型零、NOTI 37、USERINFO 子类型一。后续 SET_USER_POSITION 仍由既有城镇链发送并确认 USER_AREA/AREA_USERS。客户端等待城镇回应时会消费并保存前面的通知，后台线程在入场确认时将完整本机角色数据交给主线程。详见[等级、转职与城镇属性同步](character-growth-session.md)。

`0x0042C484` 读取的进度正文为 23 字节。`0x0042C798/0x0042C7DC/0x0042C826` 分别用编号词条 A4C9/A4CA/A4CB 消费组队、师徒及奖励经验。末字段不是胜点增量；本轮修正了上轮草稿的字段命名，字节布局不变。

## 持久化和属性所有权

新增 `character_progress`、`character_items`、`character_skills` 三张角色所属的项目 MySQL 表，以及账号所属的 `account_currency` 表。它们是本项目持久化适配，不声称是原客户端内存结构。角色数据以实际角色主键拥有，删除角色级联清理；点券以账号主键拥有，切换角色不会重置。已有角色在首次装载时建立进度记录；不会把选角默认外观当作已拥有物品。测试物品和非零货币只写入测试自己创建的独占数据库。

默认货币和经验零、体力 100 来自参考 `Models/CoreModels.cs`；仓库容量 8 来自 `Data/CharacterStore.Core.cs` 的原表初始化。初始技能来自对应职业 CHR 的 `[initial value]` 声明。装备和背包直接装载数据库真实记录，镶嵌正文沿用原空间及槽位格式，不猜测可变长度。

选择成功正文偏移 5 的四字节点券沿用参考 `RequestPackets.BuildSelectCharacterOk`，独立于 NOTI 13 中空间零的三种角色货币。物品栏 `0x00977408..0x00977653` 消费者将复活币、点券、胜点和金币分别绘制于左上、左下、右上和右下；单位词条为 5266/5268/5267/5269。`0x00976DE0` 给角色货币每三位插入逗号，点券则走 `%d %s`；不能把四个值按槽位顺序套上同一个格式。中文词条复用同一 Citris 客户端 `Citris.dll` 的本地化资源，机器记录同时保存语言正文和 DLL 摘要。

`AttributeRecord` 共用原 36 项紧凑数值字段。服务端按当前职业 CHR、等级及转职生成前 82 字节数值字段和体力字节；客户端将 USERINFO1 的 83 字节原段交给同一个 `CharacterAttributes` 换算。原 `4DD440→4DE3C0` 的字段宽度、量化和 getter 不在 UI 中重写。

`ActiveCharacter` 持有当前角色执行器，属性和 HP/MP 保存在执行器中；`PlayerStatus` 仅提供借用投影，HUD 与个人信息共同读取，不维护数值副本。HP 复用已实现的原公共初始化，MP 使用与技能运行时共用的初始化入口。窗口切换、拖动、地图重建不会重新初始化数值。返回角色列表、断线或换角色释放旧窗口及数据，不能继承上一角色的库存或输入捕获。

当前数值上下文仍限定为已核实的体力百分比 100、无装备额外属性和异常追加路径；非 100 的体力修正尚未接入，不静默套用普通路径。个人信息现显示原三十项，滚动条、悬停说明和公共 getter 的来源及边界见[个人信息属性、滚动与说明](personal-attributes.md)；装备及附加效果的来源安装仍未完成。

## 验证入口和边界

```powershell
cargo build -p dnf-client -p dnf-server -p dnf-tools --locked --target-dir target/game-ui
$env:DNF_TEST_CLIENT = 'D:/vscode/dnf-classic/target/game-ui/debug/dnf-client.exe'
$env:DNF_TEST_SERVER = 'D:/vscode/dnf-classic/target/game-ui/debug/dnf-server.exe'
.venv\Scripts\python.exe -m unittest discover -s tests -p test_game_ui_session.py
```

完整验证入口为 `.venv\Scripts\python.exe tools/verify_game_ui_session.py`，日志和逐阶段结果保存在 `artifacts/game-ui-session/verification.json`，入场后两窗口截图为同目录的 `session-both.png`。开发配置只对 PBKDF2/SHA256 热点启用优化，密码哈希格式、算法参数和握手时限保持原值；隔离测试的三次认证由约 2.23 秒降至约 1.40 秒，测量记录见 `auth-performance.json`。

测试使用随机空闲端口和独占 [MySQL](mysql.md#回归与复测) 数据库，不操作桌面、不停止用户进程。真实 TCP 回放覆盖数据持久化及重启、I/M、窗口遮挡与拖动、Esc 关闭业务窗口后保留城镇 HUD、返回和换角色。网络装载后的全部 36 项属性与隔离 x86 中的原 `4DD440→4DE3C0` 结果逐项比较。既有创建角色、城镇完整像素和动画回归继续运行，城镇像素参考独立组合了新增 HUD。

手工运行时需使用同一轮新构建的服务端和客户端。进入城镇后按 I/M 打开窗口；有这两个窗口时 Esc 关闭它们并保留 HUD。没有业务窗口时，Esc 仍沿用项目原有的返回选角行为，原系统菜单尚未接入。

只重新构建和启动客户端，不会更新已经监听的旧服务端。本机曾出现默认端口仍由 `target/town-review/debug/dnf-server.exe` 提供服务，而新客户端运行于 `target/debug` 的情况：旧服务端返回了区域确认，却没有发送 USERINFO1，因而在安装界面数据时以 `local character details missing on town entry` 退出。该故障已使用真实数据库的隔离副本复现；改用当前构建的服务端后，同一角色能完成入场和 I/M 窗口打开。

入场协议消费者现在在交出 `AreaState` 前检查本机 ActorId 对应的 USERINFO1。缺失时沿用网络请求失败的断开流程及原编号 147 连接消息，控制台记录缺失通知和重启服务端的诊断；不在窗口中伪造属性、库存或默认角色资料。新增回归通过透明 TCP 转发仅删除真实服务端的 USERINFO1，同时保留其它通知和区域确认，验证客户端返回选角、正常退出回放且释放角色租约。

后续动态属性、公共自动恢复和 HP/MP 对等更新已接入同一活动状态，具体传输和验证边界见[正式角色会话、动态属性和 HP/MP 对等更新](character-session-attributes.md)。[技能快捷栏](skill-quickslot.md)已支持初始位置、拖动换位与冷却显示。[经验条](experience.md)现已读取本级进度。[物品拖动](item-drag.md)已接入城镇装扮栏与徽章页。普通物品栏拖放、使用、普通装备结算、其余个人信息页面和导航菜单仍未完成。入场接入阶段使用离屏验证；本次呈现修正另在用户授权的既有官方客户端观察窗口、截图，并以 I 开关核对物品栏，随后关闭本次打开的物品栏。原指令和局部画面证据不代表全部 HUD 和物品业务的动态一致。

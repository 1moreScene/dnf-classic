# 天界可骑乘对象核查与城镇 COS 变身

## 版本和结论

本机 Citris-60 50325 的天界登记了根特外围、东门和南门。尚无证据能把跳跃键、可骑乘对象和战斗技能栏替换连成这个版本的可执行流程。保留现有跳跃、职业指令、快捷栏和触屏技能布局。城镇有 18 件可用的 `[disguise]`，持续 300 秒，换外观时保持本人的技能、生命、装备、移动和碰撞资料。

| 核查对象 | SHA-256 |
| --- | --- |
| raw-exe/DNF.exe，x86，映像基址 00400000，以下为 VA | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| 原版 Script.pvf | `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230` |
| 项目宽屏 Script.pvf | `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697` |
| Citris60-Server-src-20261206.zip 内 Handlers/Items/TeleportAndDisguiseHandlers.cs | `caa99add3b032a62634f82a395fc427d2cfdc1ccfa20fab67beee0002dcd7907` |
| 同包 Handlers/Items/InventoryHandlers.cs | `9bb33fd28ec50c51d15a8d9437e846502c2bf74e9c938898ea92aa023eee99e8` |
| 同包 Proto/Core/CitrisCompat.cs | `72fb2c65dfcb1940fc649f17df28e7d6289a3b16e3d42a6539e77812e0472ee3` |

### 根特

* 两份归档 `worldmap/antberr.wdm` 都只有 80、81、82。按 [DGN 迷宫和任务分支](antberr.md) 分别可选 18、20、32 张图，另查了南门目录仅登记的 5 张图。75 张 MAP 共有 803 行普通及特殊被动物件，共 29 个编号。见 [test_gent](../../tests/test_disguise.py) 的集合和 [根特审计](../../tools/audit_antberr.py)。天堂炮、GT-9600 等走怪物控制流程，GT-9600 还可作为任务分支领主。
* `passiveobject/actionobject/monster/riding/` 有 25 OBJ、26 ACT、87 ANI、11 ATK、10 PTL。25 个 OBJ 均不在 `passiveobject.lst`。对目录外的 LST、DGN、MAP、MOB、STK、CHR、SKL、ACT、AI、OBJ、EQU、ETC 统一大小写和路径分隔符后检索，未见 `riding/` 引用。此结论只覆盖这里的版本、脚本注册和已查调用路径，未排除其他版本或未注册的开发资源。
* 物品按注册 STK 的类型和参数分组。4025「人偶师的变身道具」是任务物品。[变身贝亚娜](battle-mage-teana.md) 的 72DEF0 提供独立技能显示，与城镇物品分开。

## 道具和原版调用链

[逐件原名、注册路径、目标、时长、冷却毫秒和 ANI](evidence/disguise.json) 来自两份 PVF 的同一批声明。下表的目标编号按物品顺序列出。

| 物品编号 | 原对象 | 目标表及编号 |
| --- | --- | --- |
| 7432–7436 | 凯丽、莎兰、风振、G.S.D、歌兰蒂斯 | npc.lst 17、12、6、7、45 |
| 7457–7462 | 哥布林、十夫长、冰霜哥布林、烈焰哥布林、落雷凯诺、胆小哥布林 | monster.lst 1、5、8、7、9、10 |
| 7494–7496 | 圣诞哥布林、鲁道夫哥布林、雪人哥布林 | monster.lst 23、24、25 |
| 7511、7552 | 牛头肖塔、助威牛头怪 | monster.lst 15、56039 |
| 7578、7579 | 婚纱哥布林、婚纱路易丝 | monster.lst 61731、61732 |

1. `8D881C…8D8846` 将 `[disguise]` 写入 STK +A4 为 15h。工厂 `59E099 → 59E0C0 → 595480` 分配 214h，RTTI 为 CNDisguiseStackable，虚表 D37A44。+C4 的 `58A170…58A20D` 要求模式 1、本机用户存在、用户 +23C 为零。
2. `48915B` 和 `417AA0` 关联命令 47 的申请和成功回调。+C0 的 `58A210` 经过 `47F700` 后检查成功标志、整数表至少两项和字符串表至少一项。本版各物品恰有两整数和一个字符串。+70 的 `[int data]` 第 0 项是目标，第 1 项是秒。+80 的 `[string data]` 首项与 D35BA4 的 npc 或 D35AB0 的 monster 比较。
3. `58A29E…58A2B6 → 4B1B50` 将持续秒数乘 1000，设置本人虚拟角色 +7A8 的计时。`58A326…58A35E` 提交 E0，正文为 u8 类型（1 NPC、2 怪物）和小端 u16 编号。E1 无正文。身份通知 2 的子类型 0 在副职业字段后由 `424D61、424D6D` 读取这三字节。全零表示原角色。
4. `4B2F8F` 读取用户 +23C 和 +240。`4B3037…4B3050` 判断两轴是否都为 4。静止 NPC 经过 `4B3188 → 560590 → 4A4BA0` 使用 NPC 的 `[field animation]`。移动时 `4B3265…4B32A6` 仅由本人清类型并发送 E1。怪物静止走 `4B31D3 → 514DF0`，移动走 `4B32CE → 514BB0`，先读 +720/+724 的直接动作，缺失时才通过 +764/+768 的 ACT 取 `[BASE ANI]`。没有创建带 AI、命中或独立技能的战斗实体。
5. `4B31DB、4B32D8` 使用 +7A4 保存主体，虚表 +FC 绑定，+D8 经 `AD9BC0` 重新播放，+7D8 记录移动状态。`4B2FBC` 拆下旧动画。`4B1C9B` 载入 D24240 的 `Character/Mage/Effect/Animation/WarpCloud.ani`，+7DC 保存。切换和解除的 `4B2FEA、4B320D、4B3308` 使用 D24538 的 HWANSU_OUT。相同身份重发不重复播放。原角色姓名高度可追到 `4B41EE → AD61F0`，变身后的项目实现取待机首帧边界，尚未与同版实机逐像素比对。
6. `4B2F42…4B2F8A` 通过 `4467F0` 判断本人到期并发 E1。观察者根据服务端身份还原。桌面背包右键、物品快捷键、触屏背包原有使用按钮复用同一使用检查，摇杆、点击移动和方向键共享城镇移动状态。变身生效时触屏详情收起其他 COS 的使用按钮。没有增加取消按钮或战斗技能键。

触屏物品详情直接使用原 STK 的 `[icon]`。7432–7436 全部指向 `Item/stackable/consumption.img` 第 336 帧，原图就是问号。7579 为第 447 帧。宽屏触点回放把详情中这两帧的不透明像素逐一与原 IMG 比较，并检查使用前后技能格与角色属性。

## 频道和生命周期

* `Proto/Core/CitrisCompat.cs:454,529` 将内部命令 229、230 对应到线上 224、225。线上 229 已另有用途。`Rules/World/WorldAndPvpPackets.cs:464–467` 写入身份。`Handlers/Items/InventoryHandlers.cs:1103–1122` 在 47 成功时同一事务扣一件并记录冷却。16 件有 10000 毫秒冷却，7578、7579 未声明，参考服按 10 秒登记。物品栏和冷却分别走通知 14、185。
* `Handlers/Items/TeleportAndDisguiseHandlers.cs:277–318` 校验城镇、存活及目标类型和编号。E0、E1 不回命令应答，更新自己与频道观察者的身份。`Session/Town/ServerSession.MainLoop.cs:100–106` 处理空闲到期。参考服在传送道具成功后（227–229）和 `Handlers/Dungeon/DungeonRoomsHandler.cs:95` 清理状态。项目普通街道切换保留变身，单人及组队首房入场获准后清理，取消选图保留。当前项目未发现上述传送道具的使用入口。
* 项目额外限制了参考服允许的独立 E0。服务器只接受本人本次已扣物的对应目标，从扣物开始计时，重复发包不续时。NPC 的 E1 漏发时，频道还会根据位置移动兜底。未收到 E0 的待确认记录不公开，E1、到期、成功入场或退出当前角色均能清理。冷却写入角色库，外观状态只留在选角会话。

## 复核

* `python tools/disguise_resources.py` 从本机原包选择性打包 19 份 IMG 和一个音效，生成 town-disguise 两份清单。加 `--check` 比较 74 份脚本、资源和目标表。
* `python tests/test_disguise.py -v` 核查归档、用 Unicorn 隔离执行原许可、使用和移动分支，再以临时频道验证扣物、广播、入场、桌面和触屏。隔离执行替换了公共用户查询、时钟和部分收发函数，不代表原客户端完整实机运行。
* `DNF_COS_REALTIME=1 python tests/test_disguise.py TownCostume.test_identity -v` 两条连接仅发送频道心跳，等待服务器自主还原。`cargo test --locked --offline -p dnf-client --lib town_disguise -- --test-threads=1` 检查主体、方向、重复身份和时限边界。画面使用 854×480 宽屏。

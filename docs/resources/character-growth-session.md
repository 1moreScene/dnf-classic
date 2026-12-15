# 等级、转职与城镇属性同步

## 角色资料来源

服务端从已选角色的 `characters.level` 和 `characters.grow_type` 取数。选择成功后按背包、USERINFO 子类型 0、PROGRESS、USERINFO 子类型 1 的顺序发送。管理端直接调整等级或转职时仍按后三项的顺序同步。[经验结算](experience.md)单独遵循通知 37 在前的顺序。三个通知使用同一个 SQLite 事务中的数据，完整属性由 [AttributeRecord::for_level](../../crates/game/src/character/attribute_record.rs) 读取本职业 CHR 生成。服务端不接受客户端指定等级、转职或属性。

[参考服务端](../../references/Citris60-Server/src/Citris60.Server/Handlers/Core/CharacterHandlers.cs) 的选角流程及 `sendUpdatedStats` 在城镇先发身份再发详情。字段布局核对 [BuildCurrentCharacterInfo、BuildCharacterDetails、BuildProgressUpdate](../../references/Citris60-Server/src/Citris60.Server/Rules/World/WorldAndPvpPackets.cs) 及 [AdaptUserInfo](../../references/Citris60-Server/src/Citris60.Server/Proto/Core/CitrisCompat.cs)。子类型 0 在当前版本的单角色包长为 72 字节加角色名、宠物名、公会名的字节数和每行 14 字节外观。服务端只写已有的角色和穿戴资料，其余尚未接入的字段使用空记录。

以下两项是本项目的同步安排。

- 除了服务端主动发放经验之外，仍保留对外部资料调整的检查。城镇会话处理命令后检查已提交的等级和转职，包括现有客户端空闲时每 20 秒发送的保活。资料变化时才重新读取 CHR 并下发属性。该检查不在空闲连接上另设定时器，数据库在两次命令之间的中间值不会逐个下发。
- 身份同时带等级和转职，因此先发身份，再发进度和完整详情。曾复现先发进度会用旧转职和新等级重算一次，把 60 级鬼泣的当前 HP 从 2625 降到 2425，随后切换为 55 级狂战士也无法恢复。现在只按同时有效的两个字段计算，当前 HP 保持 2625。此用例检验资料替换，不代表存在游戏内降级转职途径。

## 客户端与原指令

固定版本 `raw-exe/DNF.exe` 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。见[指令](evidence/character-growth-session-exe.txt)、[虚表及来源摘要](evidence/character-growth-session-exe.json)和[既有成长证据](character-common-attributes.md)。复用 REA 静态记录 [ev_05c41b1c8dfb66b5bff03248f2a64769ede204d08ac832aa6c6e16529e3c2e97](evidence/character-common-attributes-rea.json) 中的 `004D3DC0`。

| 原地址 | 观察与实际用途 |
| --- | --- |
| `423C7C..423CF2`、`424861..42493F` | 读取子类型、数量及两字节 ActorId。职业之后的字节低四位为转职，右移四位后取低三位为觉醒，随后单独读取等级。 |
| `424EED..424F56`、`4E4EA0`、`4E4BE0` | 身份进入虚表 `+5E0`，职业、转职、觉醒和等级分开安装。未觉醒读取职业名称，觉醒编号 1 对应 `907405..9075C5` 写入的该成长段首个觉醒名称。个人信息从 [A0AB98](evidence/game-ui-presentation-exe.txt) 读取职业文字。 |
| `42C484`、`42C950..42C969`、`4DF050` | 进度通知给 `+5D8` 传入经验和等级。该函数处理经验区间，不能仅凭它断言原版会在这一步重算全部属性。 |
| `423DF9..423E9B`、`4DD440`、`4DE3C0` | 详情读取经验和带长度的属性记录，调用 `+5D8`、`+5E4` 和 `+5EC`。详情已是完整属性段，安装时不再加一次成长。 |
| `4D429E..4D4456`、`4D4F6F` | 复用既有 CHR 紧凑记录乘加及安装机制。至十八级使用成长一，之后按转职选择成长段。觉醒位不参与该索引。 |
| `A54781`、`A07430` | HUD 等级和个人信息属性使用同一活动角色。头顶和个人信息姓名行从同步后的选中角色读取等级。 |

客户端按完整 ActorId 过滤本机通知。校验整包后才更新身份和进度。等级或转职改变时，活动角色使用公共成长重算，保留死亡状态、恢复时钟和当前 HP/MP，HP 超过新上限时沿用原钳制，MP 继续使用原写入语义。重复身份不会重置已安装的详情。区域确认前若旧详情之后又收到成长变化，使用最新等级和转职构造属性，详情仍提供技能；如又收到新详情，以新详情的数值为准。入场只初始化一次当前 HP/MP。

以上仅描述临时成长重算。完整详情到达后，城镇按变动后的最终上限刷新当前值，升级时恢复两项。副本控制端仍按升级标记同步。详见[完整属性生效时刷新当前值](experience.md#完整属性生效时刷新当前值)。

## 复验

- `.venv/Scripts/python.exe -X utf8 tools/character_growth_session_evidence.py` 复核原指令、虚表和引用文件。
- 构建默认 `dnf-server`、`dnf-client` 和 `pvf-tool` 后运行 `.venv/Scripts/python.exe -X utf8 tests/test_growth_session.py -v`。使用隔离 SQLite、真实频道及离屏正式客户端。除专门验证旧详情之后收到新身份的用例外，代理只按命令时序修改测试库，服务器通知原样转发。各检查点将 36 项基础值与隔离执行的原指令逐项比较，并检查实际 HUD、城镇头顶、M 窗口文字和重进后的数值。
- [协议回归](../../tests/test_player_data.py)覆盖同低字节不同 ActorId、远端更新、重复身份、非法成长、截断和尾部多余字节。成长与正式会话检查已纳入 [verify_character_session.py](../../tools/verify_character_session.py)。

本页的原始会话验证使用鬼剑士。经验、SP 和在线升级见[后续验证](experience.md)。此处的转职资料替换不包含转职任务或觉醒流程。未运行原客户端整机联机比较。

# 女神枪手 · 漫游枪手与沾血蔷薇

[分项验收记录和测试入口](at_ranger_acceptance.md)

## 本机依据与取值范围

原版 raw-exe/DNF.exe 的 SHA-256 为 93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a，原 Script.pvf 为 5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230。[原表及指令区间散列](evidence/at_ranger.json)由 tools/at_ranger_resources.py --evidence 导出。原包、项目包分别取散列，逐项核对角色、SKL、ANI、ATK、OBJ、PTL。--build 使用维护脚本重打缺少的 IMG 和声音，来源见 dnf-client/at_ranger-resources.json。

职业 5、转职 1。Citris60-Server 的 Rules/World/CharacterGrowthAndSkills.cs 第 275 行 SkillLearningMaximum 用转职下标取普通上限，觉醒后以转职 × 2 + 觉醒 - 1 取第二表，再取两者较大者。客户端 98B55D…98B794 还要符合适用职业。94、100 的普通列都为零，第一次觉醒分别开放至 10、20，实际学习另查等级、前置、SP。100 的前置是 6、32、35。NPC 表 27 → npc/albert.npc 的 [skill] [at gunner] 登记 2、11、40、42。阿尔伯特走 98B768，11 因本转职适用仍由本职导师教授，2、40、42 走任务 355 和 [steel learning skill] 检查。55 是职业专精，不由按钮发动。

## 双枪极舞刃 100 的原版调用

S 表示当场景静态列，L 表示实际等级列，均从零起。以下为原指令证据，运行验证范围另列。动作号、ATK 号分别取 ATGunner.chr 的 etc motion、etc attack info。角色 05 状态到达后两席选择同一身体、装备与附层；除技能通知之外，原 4FA3A0、+2CC 的创建由控制席给出，远端按 15 创建、13 命中、17 退场，参照 [OBJ/ACT](objects.md)、[PTL](ptl.md) 和 [钉刺射](at-gunner-spriggan.md)。Citris60-Server 学习规则不能证明客户端动作、命中或逐帧时序。

* 7271D8…7272E7 先 56B360 查询 100，非变身调用 +78C(100,1,1,1)，状态 45。713C80…713EED 选动作 66，4F5920 附加对象经 562690 读取 L0、1、2，安装状态 10、11、27，562570 S0 → 4F3210 设置期限。Start1…3 层 1、-1、2。6FE180 检测存活，71ABF6、70CD52 涉及暗屏和结束。702420 跳转表 702DFC / 702E50 按状态切换允许技能。
* 727604…727857 的 Z 为 46 [段]，DD4D70 给三处续段帧。713EF2…71412F 选 68+段、ATK 10+段，4D9B00 取 L8+段，DD4D7C 给附层数量。第三段 71FE9C 在帧 3、6 经 +1AC 清空历史，第四段 71FF0E 在帧 2 改 ATK 14 和 L12。奔跑、空中 Z 为 47、48，动作 72、73，ATK 15、16，L7、19，移动参数取 gunner.sd。
* 714562…7148C4、708D8F…708E87、7201C4…720647、727862…727A07。X 为 49 [0]，动作 74…82，714597…7145B1 的 X 轴直向、斜向速度为 143、119，Y 轴为 114、95。7145D7…7145E5 用编号 100 调用 562570 读取 S12 乘 0.01，发射与后延迟读 gunner.sd，后延迟按攻速折算。原 5C37C0 的 100 消息载荷第一个字节为零，达到 S11 后再按切 [1] 选择动作 83，帧 4 出两发。普通和末发都是 22275，分别取 L13、14。奔跑与空中为 50、51，动作 84、85，22276、22277 的参数取 L15、16。跳射次数取 S1。接收席不能再次结算。
* 7214DC…7215B9、721916…721A91 走 3、7、6 原输入，+78C 最后两项关闭。6FE1A0…6FE27C 覆盖冷却为 S2、4、3。翻腾攻击 52 [0] 起跳准备，727E0E…727FD3 按 +2EA0 的绑定组、帧和动作结束选择 [1,0] 或 [1,1]，714E5C…71507A 动作 86、87 和 ATK 17，L3 攻击，最低、最高速度和重力取 SD。结束回跳跃 [1,0,0]。锁链截击 53 [0/1] 选 88、89 和 ATK 18、19，L4、5，728021 在帧 4 起查 X 或 6。70AD2A…70AE65 第二段成功接触、类别和方向距离通过后以 S7、S5、S6 进入 5AC9A0。旋转刀刃 54 选 90，728114…728263 帧 2 在 (60,0,90) 发 22273、22274，L6，S8 运动时长、S9 方向角和 S10 减一。
* 727241…727292 变身期间再按 100 直接请求 55 [0]。7155C2…715DB0 及 72731E…7275E9，血腥狂欢按 [0,1,2,3] 换动作 91、92、92、93，后两类 ATK 20、21，562760 L17、18，S13…15 控制连按和次数，S16 参与段内判定。720C7B 后位移取 SD，720DE6…720E5E 独立 FinishFinalEffect 调 4BA080(3)，不复制攻击。
* 对原映像隔离执行 610710 得 22273 → 602AF0（D83114），22274 → 602BD0（D834AC），22275…22277 → 602A80（D82D7C）。684E50、684FD0 分别读取附加数据，685060、685370 使用 TwinGunbladeGunhawk.ptl 和 521F20。684E10、685180 检查 PTL 有效计时、trace delay、trace hit term，685316 是指定接触，685590、6857F0、685BD0 处理命中特效。三种定点枪弹依各自 OBJ 的动画结束条件回收；此处没有随机选普通枪弹的依据。

## 输入与结算路径

* 角色详情按 job 5 走 skill/atgunnerskill.lst 和 ATGunner.chr。学习侧的 skill/learning.rs::teacher_limit 与 maximum 分别校验导师可见性和实际学习上限。任务 355 与 NPC 27 另由偷学入口核对。技能 100 的前置等级为 6 级数 5、32 级数 1、35 级数 5。切换角色时只在确实具备技能的女枪上加载觉醒动作。
* 100 从 PlayerCharacter::install_skills_with_equipment 或 install_pvp_skills 安装。普通地下城走模式 0，决斗场走模式 4，技能伤害仍经过 CNRDSkill::fixed_damage、技能等级和 SkillModifierChain。技能 100 的 league ban 与 PvP start cool time 是两个门槛，不能因存在 PvP 数值就允许联赛使用。
* 快捷栏和触控 HUD 调用 skill_shortcut、skill_hold 预判。CharacterInputBindings::sample、CNCommandChecker、SkillInputCollection::match_skill 统一采样，3 在蓄力期间另以 ChargeInput 记住实际匹配的按键组。100 首次才调用标准消耗，3、6、7 在变身中走不扣物品和 MP 的原使用通知，6 第二段和 100 再次匹配走按键。3、6、7 的冷却取样点为技能使用通知。角色状态 05 进入前由 TwinGunblade::accepts 核对段号，退出必杀撤销限时变化、残影与附层，换房清理旧受体和本房物件。
* 49 按枪手 SD 的发射延迟和攻速修正后延迟进入待发。追加发射使用 1A 通知，物件另走 15。54 读方向、S8…10 与 L6，第一次创建使用 6 字节，第二次追加 1 字节。22275…22277 的附加区为空。角色与 APC 接收端分别核对主人的网络身份及发送席位。ObjectWorld::spawn_skill_stationary 登记来源、参数与收发方向，ObjectWorld::publish_from 只发布一次，若同帧退出则先消费按旧状态创建的物件。
* 64C710 写运动对象虚表 D22D94。+10 → 4A2350 返回 103 字节运动块，685154、68547B 附近写 +4C 的 yaw。+2C → 4A23D0 取 +9C，93D27D…93D282 从 +6C 时钟写回累计有效毫秒数。684E33、685229 以它与 +87C 比较，故 S8 是飞行时间。22274 在状态 2 撤下主体，延迟到达后由控制者通知 05 状态 3 并恢复基本动作和 PTL。两种刀刃共用 moving::movement 与 install_particle_motion，物件登记各自独立。
* 685BD0…685CE5 的追击表保存每个受体的接触中心偏移、次数和时间。S10 先扣 22273 的一击，685CA7 再扣 22274 的初击。6852B3…68533F 按 SD 间隔每次至多发送一次，依据当前目标坐标恢复接触点。PassiveObject::advance_twin 将指定接触交给 NativeHit。Monster::attacked_by 从 take_native_contact_for 取走目标对应的请求，attacked_by_source 与 receive_attack_from 共用命中处理，成功的普通 ANI 碰撞不会因追加命中而删除历史。接收端只消费来源身份、目标、上限和已收接触信息允许的 13。13 的去重和拒绝非法包是本项目的防重复检查，原版对恶意报文的全部处理尚未证实。
* 7157DD…7158DF 创建四组独立特效时钟。715AB7 以各自的主体长度按组索引错开四分之一周期，720A08…720BFA 在各组结束时取三次 92B830，以 43F720 插值旋转、横向及垂直偏移。720D02…720EB0 结束阶段用两层闪光、54A540 的镜头和 Z 加 50 的独立动画，4BA080(3) 只修改显示实例。主动画的受击类型和攻击框由 CHR → ANI 帧消费者保留，公共命中历史只在攻击切换及已核实的分段时刻更新。

## 对照与复查入口

| 原技能 | 运行入口与相关证据 |
| --- | --- |
| 3 上旋踢、4 后撩踢、6 钉刺射、7 刺踢、14 BBQ、35 音速劫击、94 隐匿切割 | [抓取](at-gunner-spriggan.md)、[近战](gunner-melee.md)、[音速劫击](at_ranger_sonic.md)、at_gunner/at_ranger_cut.rs 的六个实际调用和对象 22263…22268 |
| 9 枪舞 | [枪舞与乱射的共用入口和职业差异](at_ranger_dance.md)、gunner/at_ranger_dance.rs、evidence/at_ranger_dance.json、tests/test_at_ranger_dance.py |
| 10 远程格挡、26 复仇反击、51 双鹰回旋 | gunner/ranger_hawk.rs 与 ranger_hawk/double.rs，接续和回收共享，女枪专属坐标在动作分支取样 |
| 15 移动射击、72 多重爆头 | gunner/ranger_rapid.rs，女枪选择自己的 SKL 和 CHR |
| 5 爆头一击、11 快速拔枪、20 回头一击、22 左轮精通、23 快速填装、24 强制 - 爆头一击、32 三重控制、55 漫游枪手皮甲专精、60 死亡左轮 | [射击](gunner-shot.md)、gunner/ranger.rs、gunner/shooting.rs、gunner/windmill.rs、character/mastery.rs 和 tests/test_at_ranger_shared.py |
| 100 双枪极舞刃 | jobs/at_gunner/ranger/dual_blade/mod.rs 及同名目录、passive_object/at_ranger.rs、tests/test_at_ranger.py、tests/test_at_ranger_touch.py |

原客户端、服务端与自动化范围分开记录。脚本审计、模拟收发、两张战斗表之间传递编解码后的通知均不能代替真实进程间时延、丢包和手机实机操作。手机测试使用项目触控设备事件和离屏画布，不能据此推断真机帧率。

## 22273…22277 的附层和接触点

* 68509F…6850BA 经 +80(0) 和 +104 将 22273 的 ETC 0 挂在第 1 层，基础和附层共用身份。D83114+14 → 684D60 在原运动块存在时取 +2C，S8 减去该值作为 BC7400 第三个参数，在最后 100 毫秒内从 255 到 0。AD79D0 覆盖两份动画的透明度。ObjectWorld 推进 PTL 后调用 update_class → advance_twin，actor_view 读取运动块透明度并同时处理两层。
* 602BD0 → 602C45 → 685A40 为 22274 新建 CNDrawFootprint，66DA50 的参数为 1、1、0、0、0、0。685B2C…685BAE 共循环八次，DC32C0 的编号按 (i & 3) + 1 选择四种原 ANI，92B830 取模 100、BC7400 从负十到正十插值、取整转弧度、AD8EB0 作用于每份模板。+4 注册间距 50。D834AC+18C → 684F10 在普通绘制遍的状态 3 调用 +10，状态 3 或 4 会调用 +8。没有因该条件单独创建状态 4，685229…685237 实际到期调用 +170。87E190 把上一模板号置为负一，87E1B0 写 +34 为零，87F601…87F62E 按顺序循环。87F5CE…87F5FB 判断投影距离，87F80F…87F91E 插值和方向，87E0F3 → AD7AA0 在模板旋转上更新方向差值。复用 launcher_bomb/footprint.rs，新增 ordered 路径。actor_view 只给普通绘制遍提交拖尾，绘制不产生受击框或第二个 15。角度通过独立的视觉随机状态抽样，未声称其和 Windows 系统时钟逐帧相同。
* 6148B9、6148F5、614931 给 602A80 第三参分别传 0、1、2，5EBA30 把它存于 +87C。68565B…68573C 按种类处理 GunHit：模式 0 沿用方向，模式 1 取自己的 X、Z 减去 +198 所指角色此刻的坐标，FPATAN 取角度，模式 2 取负四十五度。6857AE、6859FE 的 Y 来自受体 +9C，X、Z 取接触中心。tests/test_at_ranger.py 对原 610710 逐项执行并核对实际栈参数。685933 和相同构造入口写 D248F4。6859AC、685EB2、70AFDA 的 +14C(1, BC7400(-0.8,0.8,92B830(0)%100,99)) 经 4A5EC0 写 +1A8。绘制前 4A73BD → +150 → 408850 验证非零，4A73C7 → AD7AA0 把该值与 +108 的差加到动画 +84，递归已挂附层。因此 GunhawkHit、FinishHit 每实例只采样一次弧度，不把它当成角速度或碰撞范围。
* 70A120 是角色局部刀光，+D4 → +114 → +48 与本人相等时才按 92B830(0)%100 比较概率，70A18F…70A1B2 根据末参在 DD6650、DD66B0 选 KnifeHit、KnifeHitFinish，角度由 BC7400(-45,45,n,99) 截整后转弧度，70A266 把层写成 6，70A279…70A289 使用接触框三轴中心。46 为 50%，47、48、52 和通过有效受体检查的 53 为 100%。55 在阶段 3 前取 20%，阶段 3 取 100% 并改用末击，独立 FinishHit 仍取受体 Y。6858BD、685DB8 分别是 22273、22274 的 100%、50%，不受角色已经换动作的影响。6855E1 → 70B940 在 22275…22277 的本机视角以 50% 调用 600F60，时段 40、0、40，透明度 20，颜色 FF0000FF，效果 0，层 2。角色的显示抽样沿用 92B830 模型，使用当前场景时钟与独立种子，不影响 13 受击随机。
* DungeonScene 的换房先在 leave_room_objects 登记随行物件并移除旧的吸附和网络身份，再由 place_in_room → reset_with_followers 更换表。变身计时由角色持有。旧房内的重复 15 在动作切换后仍拒绝，新房重新申请同一编号时按新场景重新处理。

## 验证入口与边界

* tests/test_at_ranger.py 的 test_motion_protection 读取两份档案的 28 个女枪觉醒主体动作。Start、Dash 不含 DAMAGE TYPE，另外 26 个动作每帧均为 1。运行侧沿用 CharacterMotionPlayer::frame_damage_type 和 CharacterRuntime::hit_damage_type 叠加角色与装置保护。没有给整个变身时间加霸体或无敌。3、6、7 的变身派生分别读取 S2、3、4，脚本变更验证在 at_ranger_twin_hold_and_throw。受击类别、冲刺和跳跃的断言见 at_ranger_twin_dash_air_and_protection。
* 100 的起手、指令匹配、自然到期、再次发动与主动终结分别在 at_ranger_twin_command_timeout 和 at_ranger_twin_weapon_and_ending。限时属性由 CommonSkills::tick 统一回收，随后同帧再恢复女枪技能允许表。变更 S0、S8、S10、S11 与伤害列的断言作用于实际附加对象、原始附加区、ATK、已生成的 OBJ 与接触数量。技能的每一次派生都读取施放者本人当时的 SKL 和修正链。
* 两席对战测试 dungeon/battle/peer/tests/at_ranger_twin_party_test.rs 用实际角色动作和被动对象，在两个战斗表内交叉发送 05、15、13。按两席轮替和两个受击者检查 22275、22273、22274。receiver 拒绝同一 13 的再次提交。另一项 at_ranger_twin_party 校验附加区、席位、乱序、重发、同房重复、跨房身份复用和拖尾。tests/test_at_ranger_party.py 另外沿用 test_party_combat 的真实独立客户端进程与测试频道，只写临时数据库，产物保存在 artifacts/at_ranger/party.jsonl。此脚本是否实际执行以运行日志为准。
* 维护脚本的 prepare(client, output) 同时接入 tools/common_skill_resources.py 和 tools/verify_client_resources.py。角色视图、动作测试、地下城和音频索引分别挂载 at_ranger、at_ranger_sonic、at_ranger_dance。当前双枪极舞刃清单提供 139 个脚本的来源校验、两个图像增量包中的 41 份 IMG 和三个音频包中的 27 份声音。图像包和原包按路径和正文逐一比对，音效复用已登记源。相关技能另见[枪舞](at_ranger_dance.md)、[隐匿切割](at_ranger_cut.md)、[共用射击与皮甲](at_ranger_shared.md)及[触控与队伍](at_ranger_touch.md)。

* 71AC25、720CDE 用地图主视角控制暗幕、两道闪光、镜头及 FinishFinalEffect。71AC34 将暗幕设为层 2，结束时 71AC90 → 652870 在帧号小于 2 时 AD6F00 → ADB2A0 跳入帧 2，保留原淡出。进入 55 的起手仍保留遮罩，720CF5 才直接撤下。720E50 写独立对象为层 6，720E84 给 Z 加 50，720EB0 → 521B70 绑定角色。地图独立动画统一由 EffectClip::independent、following → ObjectWorld::advance_with_source → WorldAnimation::map_layer → town.rs 的独立图形队列排序与注销。角色换动作不应把枪口固定在首帧。FlashScreen 的发起点无需再次裁剪，模拟收发两席只看见各自的全屏反馈。

## 49 的收包计时

* 714733…71475D、72795A…72797E 均通过 5C37C0 → 4F8E50 发送 1Ah，载荷为单字节 0。727879…727899 对 +3434 的比较位于施放者读取 X 前。7278C4…7278CA 的技能 100 静态列 11 限制普通连射次数。708D8F…708E9C 收到 1Ah 后检查载荷，然后用本端动作时钟与 SD 改写 +342C、+3434，并直接清除 +3424 标记。接收分支不对前次 +3434 再做输入门槛检查。
* 13:03 的独立双客户端洛兰回放中，两端均发出 3 发 22275，观察端仅看到 2 发和 1 发。此前 1A 在接收方按本地经过时间重复判断，15 又按这个计数拒绝实际物件。收包合并到同帧时会误删合法的下一发。现将 1A 用于动画定时，15 的来源和去重相互独立，普通发射以 S11 校验单次动作内的上限。首发随 49 进入，消息重放不能使 15 绕过网络号、动作、伤害、数量和席位检查。离屏检查同时读取房间内已接收的 15 编号和活动物件，区分同帧完成创建与销毁、从未到达两种情况。

## 独立进程回放

`tests/test_at_ranger_party.py` 创建一次性开发频道和两个女枪客户端。两人分别装入一级、五级 94 和 100，各自施放且接收对方。使用抽取自项目组队测试的临时数据库、建角、组队、入图和事件流。修复后先以加速时钟执行两次，见 `artifacts/at_ranger/processes-7.log` 和 `processes-8.log`。最终逐步回放见 `processes-9.log`。最后一次客户端和开发频道的 SHA-256 分别为 `2a7aca06ba28dd6c60d5b453732f11f60a66d468bb0e7e139d684f925c7b01bf`、`6a838e92fb5e0438c2abab88297a6d3eadf14f514a0d30cf5de18ec654d5b91d`。

* 第八轮加速发送每步仅睡眠 5 毫秒，双方都收到了三枚 22275 的创建，但某些 15 与 17 在同一步完成，在观察端的场上列表分别只能采样到两枚和一枚。第九轮在每个 40 毫秒逻辑步后保留同样长的传输窗口，在原逐包检查之外，进一步要求双方的活动物件采样集合完全一致。该轮耗时 49.618 秒并全部通过。
* `artifacts/at_ranger/party.jsonl` 每次画面状态变化记录本人、另一进程的本人副本。两席均经历 23、45、49、54、53、55。在各个变身动作中，观察席至少一次同时匹配施放方的朝向、主动画和坐标。由于两端分别推进时钟，接收时间不要求与按键时间完全相同。
* `artifacts/at_ranger/received.json` 由观察席 `received_twin_objects` 导出本房已登记的 100 物件。各自域号 61440 和 61441 下，22275 的编号均为 2、3、4，22273 为 5，22274 为 8。94 的 22265 编号为 1，由活动物件记录核对。两端均看见 22274 转入阶段 3，最后一帧两人均站立，各自活动物件为空。此处没有向对方发送调试记录或加入新协议。
* 该次网络回放不要求洛兰怪物站在命中范围内。单一伤害报告、重放拒绝和受体血量由两套战斗表的 `at_ranger_twin_party_hits` 检查。不能用独立进程的动作回放推断真机跨网的伤害同步时延。

## 49 的走姿、双层动作和扣发次序

同一份 EXE 的新增区间散列见 [at_ranger.json](evidence/at_ranger.json)。下列地址采用十六进制，技能列从零起算。

* 714619、71462D 将上次步态设为停止、当前手设为零。714673…714726 按 DD5370 至 DD52C8 的九个后缀装入双枪附层。714728…71472E 调用 700CD0(74,74)。700DD9…700E1E 先移除 +3850，再以当前动作减基准的差值选择 WalkShoot 的 ATBody，挂第 2 层。只有基准为 74 时，700E23…700E58 再移除 +3BE0 并挂第 1 层 ATTwinGunblade 的 AttackGun。70946F…7094E1 按最后扣发到现在的时间在 130 毫秒内将身体线条从 255 降到 0，未开火时为 0。
* 7201C4…72020A 按扣发后 [100,300) 毫秒的区间调用 703500(74,是否显示开火手)。70350B、703517 的 +E8、+EC 对应 DF2844 的 DF292C、DF2930。4A69C0、4A6A10 取物理轴速度，D23814、D23818 为 −5、5，边界均为停止。703529…70359E 先分前进和后退，只有纵向速度时保留上次步态，从静止纵移则采用前进。7035A4…703734 在反向迈步时由新动作和每份附层分别查帧起点，仅换手时复用原毫秒数。状态 27 的 15、64 与状态 49 的 100 共用 `ranger_rapid::change_pose` 和 `character::ground_motion::ground_directions`。
* 720241…720270 在实际开火时翻转 +3814，再按 6FE576…6FE692 查询枪口。6FE59F 先更新当前帧，后退时帧号反查 DD4CC8。6FE684、6FE687 的第一手偏移为 X −4、Z +16（立即数 0x10）。720376…720389 对 22275 的 Y、Z 再按当前手分别加 1 或减 2。1Ah 收包只预约，不能提前改变枪身或枪口。
* 组队的 `ActiveCharacter::motion_packet` 与 `DungeonScene::collect_motion` 发送 04 的轴速度和面向，`combat/peer.rs::receive_controlled` 写回角色物理轴。观察席的本地按键保持为空。测试 `at_ranger_twin_walk_peer` 取原洛兰地图，按两种面向核对 04 的临界速度、前后切换、纵向、停止、1Ah 第一枪、两层动作、退场及观察席无重复子弹。此测试没有替代实机组队验收。
* 700E18、700E58 两次 +104 的第七个参数均为零。4A8CDE 读取 [EBP+20h]，为零时跳到 4A8D3E，不进入 4A8880 的播完回收队列。原 ATBodyRightStay 与 AttackGunRightStay 都只有一帧，原始时长 120 毫秒。换手继承原步态经过时间，可能在安装当帧就到动画末尾。两层都应保留到改姿或离开 49，线条透明度独立衰减。`at_ranger_twin_walk_peer` 在开火后 100、130 毫秒分别检查两层仍在、透明度从正值变成零，回到站立后检查两层都已卸下。

# 初始角色的战斗声音、神枪手普通弹与滑铲

核查使用本地 Citris-60 的 Script.pvf、audio.xml、SoundPacks、ImagePacks2 和 raw-exe/DNF.exe。EXE 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。下文地址为这个映像的十六进制虚拟地址。范围限于[六个职业](jobs.md)的初始外观和武器类型、当前开放的普通攻击、跳攻、冲刺攻击、初始 Z 技能、后跳及其受击反馈。

## 声音从哪里来

公共入口 4A5F60 过滤空名，由 +118 将有位置的角色声音交给音频处理器。4498C0 另用对象号 FFFF 和无坐标入口。4CB76E、4CB7EE、4E9116 分别用于跳攻、普攻、冲刺攻击。7A6E60–7A6F54 读取职业构造保存的跳攻、跳跃、着地和后跳声音。六个初始角色的 +2070 为空，仍有公共 JUMP_END。原来客户端只消费了部分通用事件，职业构造、武器槽、分段出声和命中声音没有接齐。鬼剑士还会在上挑后保留临时语音。

4E3E70–4E4138 的 +6B8 先查装备覆盖，再读 CHR 的 `[weapon wav]`。[空栏武器](../pvf-script/equipment-stats.md)按职业编号取 27900、29000、31300、33300、35000、31300，sub type 依次为 2、0、1、1、0、1。动作实例从 CHR 读取原槽位，修改本次安装的 ATK 副本，保留未覆盖的原始 hit wav。射击另走 ETC。职业音效的帧门读取实际主体。ANI 的 `[PLAY SOUND]` 只在进入对应帧时提交，调速和解除暂停时重建时间轴不能重播旧帧。

| 职业 | 主要原指令 | 初始分支 |
|---|---|---|
| 鬼剑士 | 784331–784426、793E4C–793E9E、79CFAE–79D0B0、79D2AE、79D9D1、79D9FA | 普攻用 R_SM_ATK。技能 46 暂换 SM_UPPER_SLASH，公共入口返回即恢复，再播 UPPER_SLASH_01。普攻、跳攻、上挑用武器槽 0/2，冲刺攻击用 1/3。 |
| 格斗家 | 6DCFE5–6DD119、6F5E3D–6F5F91、6F640D、6F02C3–6F042A、6E833C | 首击用 0/2，二、三击用 1/3，末段用踢击声。跳攻公共 +508 后还有 JUMP_KICK、R_FT_KICK_JUMP 两次职业调用。Z 起手 FT_UPPER_READY，200 毫秒后播 FT_UPPER_SWING、SWING_UPPER。 |
| 男女神枪手 | 707E9D–707FC4、705710、704E70、71690F–716A65、717432、71BE0E、71BCBC、71C383、70DA8A、71EB01 | 两性共用射击阶段。按 GunnerDefaultGunInfo.etc 字符串 3、4 选择普通与末发，跳射用 3。地面准备阶段与跳射的拔枪声不同，末发拔枪等第 2 帧。Z 使用 R_GN_JACKSPIKE 或 R_FG_MROSE，第 1 帧播 JACKSPIKE_SWING。 |
| 魔法师 | 735DA3–735E9E、74D3A1、73AFC2–73B111、73661E、7448D8、7475D7、73C5A6 | 初始普攻按 2、2、3 帧取武器声音，跳攻与冲刺攻击在第 2 帧。冲刺命中与失衡有独立声音。天击先准备再挥动。 |
| 圣职者 | 75D8B6–75D9AB、774D48–774EED、761D78–761F55、7790BB、762FEB、76214B、76C93A、762310–762484 | 普攻前三段各自取声，第四段首帧 PR_4ATK0 来自 attack4.ani，随后第 3、4 帧取武器和落击声。跳攻第 3 帧、冲刺攻击与空斩打第 5 帧分别取声。 |

4FB855–4FBA32 由受击方取实际来源的 ATK，命中时使用 +158，STUCK 时按 +17C 选择 STUCK_BLADE 或 STUCK_BLUNT。初始活动角色的直接受击反应在 4C1E2B–4C1E82 取 +504，4CAA12–4CAA67 的非恢复阶段按重量选着地声。普通子弹另在 677CDC 将 ETC 字符串 5 复制到 +8A4，679B69–679B92 在成功回调走 4498C0，初装为 R_GUN_HIT。此声独立于对方的 ATK 接收和发射者后续动作。

## 普通弹的地面与墙面

1. 空栏 31300 读取 GunnerDefaultGunInfo.etc 子类 1，平射 6 次、跳射 5 次，UpAttackAutomatic、DownAttackAutomatic、JumpAttackAutomatic 的 PTL 分别引用 22004、22005、22006，寿命 400 毫秒。装备 31000 时，passiveobject.lst 的 22001、22002、22003 分别指向 UpBulletRevolver、DownBulletRevolver、JumpBulletRevolver。三份 OBJ 声明宽度、浮空高度、图层、通行类型、动作和攻击资料，都没有声明 CollisionFloor、CollisionWall 或销毁时的灰尘粒子。对应 PTL 的 `[landing type] [vanish]` 决定落地消失，另有 500 毫秒寿命。
2. 613C1A → 5F3690 安装虚表 D60034。49C040 → 4AC130 将 +B4 置为 21，满足 52322F 的标志位 1 检查。6762D9 将第一次碰撞类型 +8FC 初始化为 −1。6797D0 读取创建者资料，679902 保存武器类型。先前验证的类型 0 使用这对 ANI。
3. 52324E–5232A9 调用 +B8 和 +B4。4F81E0 查场景障碍，再由 4F82CC → 4905E0 检查地图。43E410 检查整数 Z 非负。受阻后 +288 → 675F10 只记录第一次接触，Z 大于零记 0，否则记 2，坐标写入 +904 至 +90C。`[pass all]` 没有取消这条地图检查。
4. 销毁时 +168 → 6791A0 检查自身、特殊技能、寿命、武器类型和接触记录。679313–6793DC 以类型 2 取 CollisionFloor.ani，墙面取 CollisionWall.ani。ADE260、4BA680、51F090 创建独立场景动画并复制方向和坐标。两份 ANI 均为 4 帧，每帧 60 毫秒。命中角色走 +268 的命中与贯穿流程，不凭销毁动作推断墙面。
5. 原项目在落地和到期都直接回收对象，发射物更新缺少地图通行检查，灰尘所用 IMG 也未打包。现在发射者按普通弹路径提供接触资源，共用粒子积分、地图与独立场景动画。动作验证与地下城绘制共用 actor_view.rs。动态场景障碍的完整 51C640 对象扫描尚未复现，当前覆盖已有 CNRDMap 能表达的墙面和地面。

## 神枪手冲刺攻击

状态 12 的三个分发表项 71A2A4、71A418、72869C 分别指向 70D1F9、7178A0、71C620。4EDBAE 先经 +794 → 4DAFB0 应用当前方向，4EE02E 发起冲刺攻击。起招前的方向会改变横向速度。直跑时较长，先斜跑会缩短，保持上或下并松开水平键后按 X 最短。完全松开后如果已经退出跑步，X 会成为普通攻击。

- 70D1F9–70D2AE 通过 +7A4 和 AD6F00 读取切换前目标 ANI 到第 8 帧的时间，使用起招横向速度绝对值乘 DDA914 的单精度 4.1，截断后最小取 200。减速度为该速度乘 −1000 再按时长做有符号整数除法。保存跑步帧并清零横轴。
- 7160D4 进入公共动作，安装冲刺攻击资料并播放职业声音。7178F2–717929 切回跑步主体，按保存的帧定位并暂停。原测试装备 31000 在 71C620 等待 150 毫秒。44C279–44C330 读取 EtcParameter.etc 的 `[gunner dash attack speed revision]`。71C673–71C709 以当前移动速度减性别基准、乘修正率、截断再加回基准。非决斗场使用前 3 列，动画速度走来源 2。
- 71C70F–71C765 重新启动冲刺主体并按朝向写轴。4C9040 在加速度非零时关闭该轴方向输入，后续 +794 不再按反向键改速。71C784–71C82F 在起点放 DashAttackDust1.ani 并播 SLIDING。71C8D5–71C9E5 首次及之后每隔 400 毫秒创建 DashAttackDust2.ani，经 521B70 跟随角色。主体结束后由 4EDA84、4EDABB 请求站立。

以下为初装、无命中暂停和无阻挡回放中，从滑行启动起 45 个 16 毫秒步长的横向距离。实际位置由积分产生，运行时代码没有写入这些距离。

| 角色 | 直跑 | 先斜跑 | 只保持纵向 |
|---|---:|---:|---:|
| 男神枪手 | 284.07 | 236.19 | 59.24 |
| 女神枪手 | 304.99 | 253.85 | 61.49 |

## 资源和复核

- `python tools/audio_resources.py` 生成战斗用补充清单 combat-audio.json，覆盖 92 个根标签，扣除基础清单后另挂载 189 个标签、149 份 WAV 和 15 个子包。原 ft_upper1.wav 的奇数长度 data 后紧跟未对齐的 LIST。读取器校验并取得 fmt 和 data 后结束，不改原文件。
- `python tools/job_resources.py` 重建所需 IMG。旧版生成包若与本次选择不同，工具会拒绝直接覆盖。本机已将原 jobs_sprite_character_gunner_effect.npk 备份在 artifacts/attack-audio/gunner-effect-before-slide.npk。用户的 Citris-60 源目录未改。
- `tools/job_verification.py` 的 static_evidence 和 verify_assets 可复核地址、分发表、文件和脚本摘要。输出位于 artifacts/jobs。测试使用 tests/test_combat_audio.py、tests/test_gunner_motion.py、tests/test_audio.py 和客户端 audio::tests::combat_audio，覆盖动作命令、声源、混音、图像、寿命和墙后目标。
- 滑行对照在隔离 x86 中执行 70D215、71C6D9、71C72F 各段和 4DAFB0、520B50。起招速度取回放的跑步状态，时长和参数由独立 PVF 读取器提供，朝向及属性接口由测试提供。没有运行完整原客户端做同步录音或录像对照。其他武器覆盖、特殊弹药、装备属性加成、非初始技能、决斗场、联机结算和实际声卡输出不在这组验证内。

## 换装后的武器声音

`python tools/equipment_visual_resources.py` 从 `character/character.lst` 逐职业收集全部 `[weapon wav]` 行，合并 EQU 的 `[custom wav]` 和 `etc/gunnerdefaultguninfo.etc` 中射击及命中实际读取的字符串。按 `audio.xml` 展开随机组，并复用已有清单中的 WAV。生成的 `equipment-weapon-audio.json` 由客户端音频数据库挂载。

例如鬼剑士 CHR 中下标为 1 的武器行依次给出 `R_KATANAA`、`KATANAB`、`R_KATANAA_HIT`、`KATANAB_HIT`。其中 `R_KATANAA` 的三个分支由原 XML 选择。`tests/test_combat_resources.py` 检查归档目录，`audio::tests::combat_audio` 对清单中的每个根标签执行播放与混音。

### 武器音效起播时间

鬼剑士 CHR 的光剑行下标为 5。普通挥剑用 `R_BEAMSWDA`，命中才用 `R_BEAMSWDA_HIT`。本地 Citris-60 的 `audio.xml` 把两个命中分支都指向 `beamSwdA_hit_01.wav`，没有声明 ITEM 延迟。原包和项目包的这份 WAV 正文相同，开头有 3723 个连续的 PCM8 静音采样，按 44100 Hz 计算约为 84.42 毫秒。三个挥剑样本开头的静音均不足 1 毫秒。

按项目本次选定的播放策略，`equipment-weapon-audio.json` 的 `roots` 触发的单次 EFFECT 在选定样本后跳过开头连续的纯静音。PCM8 的静音值是 128，PCM16 的静音值是 0。全静音样本保留原长度。其他入口共用的 WAV、循环、环境声、音乐和 XML 指定的延迟保持原样。该策略只改播放游标，未改资源或提前结算命中，未证实原版 FMOD 有相同处理。

窗口在控制器更新结束后先提交动作声音，绘制期间新增的 ANI 声音仍在绘制后交付。设备每取一块才允许混音线程补一块，通常预混 10 毫秒，遇到更大的回调或欠载时增加一块。旧实现会在两块队列已满时先混出第三块，再等待入队。

`python tests/test_audio.py AudioTests.test_light_sword_audio` 检查原包、空挥、命中和随机分支。`cargo test --locked -p dnf-client --lib weapon_device_latency -- --ignored --nocapture` 在本机测量从提交命令到检测到设备回调非零采样的时间，输出给扬声器的样本全部清零。该读数包含轮询等待，不能代表按键到扬声器的完整延迟。

## 怪物命中音

普通怪物和投掷物沿 `[attack info]` 读 ATK 的 `[hit wav]`。例如 `monster/goblin/attackinfo/attack1.atk` 选用 `STAFF_HIT`，本地 Citris-60 的 `audio.xml` 第 1736 行直接指向 `sounds/effect/staff_hit.wav`。原先只有角色战斗和场景音频清单，哥布林击中角色时请求该标签会在 `AudioProcessor::play` 失败。

`python tools/monster_resources.py` 收集普通地图和召唤物清单内的 MOB 及 OBJ 引用。已有两张清单时，`python tools/audio_resources.py` 也会重新检查这组声音。当前共 417 份 ATK、85 个非空根标签，其中 81 个在原始音频表中有定义。递归解析得到 129 个标签，复用其他包已有样本后，从 16 个来源包重新打包 83 个 WAV，运行时挂载 `monster-hit-audio.json`。原 XML 未登记的 `BURN_HIT`、`HIT_SOUND`、`R_KATANA_HIT`、`R_STICK_HIT` 记录在 `missing_roots`。`monster/dog/attackinfo/attack.atk` 引用的 `R_KATANA_HIT` 按[查表失败分支](audio.md)返回，不借用武器的 `R_KATANAA_HIT`。

装备和专用被动对象同样沿 OBJ 的 `[attack info]` 读取 ATK 的 `[hit wav]`。`tools/equipment_effect_resources.py` 生成对象清单后，调用公共收集器生成 `passive-hit-audio.json`，也可用 `tools/audio_resources.py --check` 核对。`passiveobject/common/attackinfo/shootingstaritem.atk` 和同目录的 `shootingstaritemhit.atk` 均引用 `SSTAR_DMG`，对应原 XML 的 `sounds/effect/magic/sstar_dmg.wav`。落下、爆炸和命中分别由不同事件触发。

`cargo test -p dnf-client --lib monster_hit_audio` 从真实哥布林的 MOB 找到攻击资料，走音效组播放与混音，校验输出含非静音样本，并逐个提交其余有效入口。Python 的 `test_dungeon_maps.OrdinaryMaps.test_packages` 对照原始 NPK 逐项校验重包内容。

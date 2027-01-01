# Citris-60 音效与背景音乐

客户端以 `audio.xml` 中的 `AudioTagDatabase` 为入口。普通窗口创建一个 [AudioProcessor](../../crates/client/src/audio/mod.rs)，控件、角色、场景共用它。背景音乐独占一条流，界面音、动作音和环境音使用音效音量。窗口重绘、角色选择与创建之间切换、同一场景的控件重建都不会重启同一首音乐。

## 怪物冲击波

[罪恶之左眼和右眼](../pvf-script/monster-attacks.md)的 30305 由攻击状态直接创建。MOB 的攻击资料槽为空，命中声来自物件的 `EvilEyeQuake.atk`，其 `[hit wav]` 指向 `LASER_HIT`（`sounds/effect/laser_hit.wav`）。打包在怪物物件递归收集结束后合并 `dungeon-monster-objects-resources.json` 内的 ATK 和怪物、召唤物直接引用的 ATK，生成 `monster-hit-audio.json`。原包对照见 `tests/test_combat_resources.py` 的 `test_attack_hits`。

[倒地恢复](../pvf-script/monster-get-up.md)创建的 30022 有独立的展开声 `SAJAHU_SPREAD`（`sounds/effect/magic/sjh.wav`），不依赖命中。

## 鬼剑士技能

连突刺（技能 11、状态 29）的声音分为武器和剑气两部分，详见[同版动作和对象](../pvf-script/mastery-actions.md)。

- `79AC43..79AC76` 经 +6B8 取武器槽 1，立即由 +118 播放。槽 3 写入本次攻击的命中声。前冲攻击和连突刺各取一次，空挥也能听到两次武器声。短剑、太刀、钝器、巨剑、光剑的 CHR 槽 1 依次为 `MINERALSWDB`、`KATANAB`、`STICKB_01`、`SQUARESWDB`、`BEAMSWDB`。
- `79AD15..79ADDC` 仅控制端持光剑、已学技能 27 且光剑精通达到静态列 0（本版 3 级）时创建 20020。`5FBD90 → 5ECCB0` 写入攻击加成，`5ECCF8..5ECD18` 将 `THRUST_BEAMS`（`sounds/char/swordman/effect/thrust_beams.wav`）写入 +7C8。虚表 `D732AC` 的 +194 指向 `4AAE90`，`4AAE9F..4AAED8` 首次更新经 +118 播放并置位 +7E4。控制端与收到 15 的角色均由剑气实例发声，和命中无关。原指令、收包及混音分别见 `test_thrust_beams_sound`、`mastery_actions_objects`、`swordman_thrust_audio`。

银光落刃使用[同版动作和对象](../pvf-script/mastery-actions.md)的两组声音。

- 起手时 `7960F1..79611D` 通过 +6B8 取武器槽 1 播放，槽 3 留作本击命中声。`796166 → 79C780` 另播 `SKYRADE_SWING`（`sounds/effect/skyraid.wav`）。
- `78DF89..78E04E` 在着地且起始高度达到技能静态列 3 时创建冲击波 20016。`639DF3..639E0C` 将 `SAJAHU_SPREAD`（`sounds/effect/magic/sjh.wav`）写入对象 +7C8。`639CF3 → 4AAE9F..4AAED8` 首次更新经 +118 播放并置位 +7E4。控制端和接收端都在创建对象时调用 `class_sound`，空挥也播放一次。命中时另读 `AshenForkSub.atk` 的 `R_SHOCKWAVE_HIT`。原指令的播放分支见 `tests/test_mastery_actions.py`，左右朝向的落地帧混音见 `swordman_render_ashen_fork`。

三段斩的 `SM_TRIPLE1`、`SM_TRIPLE2`、`SM_TRIPLE3` 分别对应 `sounds/char/swordman/sm_triple1.wav` 至 `sm_triple3.wav`，另有挥砍音效组 `R_TSLASH`。运行 `python tools/common_skill_resources.py --swordman` 更新 `swordman-skill-audio.json` 和对应的增量包，重启客户端后挂载。扩充旧包前，脚本按旧清单从同版来源重建并比对正文。原包对照见 `tests/test_audio.py`，逐项混音见 `audio::tests::swordman_skill_audio`。

命中声按 `character/swordman/swordman.chr` 的 `[etc attack info]` 下标查 ATK，再读取 `[hit wav]`。破军升龙击冲撞段（42，`ChargeCrashDash.atk`）引用 `CHASERP_HIT`，原表指向 `sounds/char/wizard/effect/cp_hit.wav`。拔刀斩（8，`MomentarySlash.atk`）和极 · 鬼剑术 (暴风式) 终结斩（62，`HundredSwordFinish.atk`）共用 `R_DRAWING_SWORD_HIT`。两个 ITEM 各占 50%，对应 `drawing_sword_hit_01.wav` 与 `drawing_sword_hit_02.wav`。`audio::tests::swordman_hit_audio` 从对象组发出请求，分别验证三个样本的选择和混音。

动画帧声音从主体动作的 `[etc motion]` 和图像打包共用的特效、被动对象 ANI 中读取。极 · 鬼剑术 (暴风式) 的主体动作 86（`HundredSwordFinish.ani`）在帧下标 2 声明 `SM_BLOOD_RAVE_ATK`，角色动作时间轴进入该帧时提交声音。另有 `finishslash.ani` 的帧下标 0 声明 `W_MOVING_ATK_FIN`，`hundredswordhit.ani` 的帧下标 1 声明 `W_WEAPON_DRIVE`。打包只收集 `[PLAY SOUND]` 引用，不在技能入口补播。三处声明和挂载检查见 `tests/test_swordman.py` 的 `test_hundred_sword_frame_audio`。

## 任务和奖励

- 命令 33 成功后，`416759..41696E` 处理任务、物品和列表刷新，`416977..41697C` 通过 `4498C0` 播放 `QUEST_ACCEPT`。失败分支 `416989` 不播放。手册、任务详情和 NPC 对话统一在 [CharacterFlow](../../crates/client/src/characters.rs) 的频道应答处处理。
- `9875A0` 打开 54 号确认框。确认时 `9B0140..9B0166` 检查在途任务并调用 `552790` 发命令 34，`9B0186..9B018B` 播放 `QUEST_ABANDON`，不等应答。取消时 `9B0126..9B012B` 仅有普通按键音。项目在 [answer_giveup](../../crates/client/src/game_ui/quest/handbook.rs) 合并鼠标和键盘确认，未发出放弃请求时不播放放弃音。
- 同一[固定版本](npc-overhead.md)的 `416B88..416BE5` 在命令 35 成功后读编号及剩余量，经 `554D80` 更新后只在剩余量为零时播放 `QUEST_COMPLETE1`。触发和建筑进度共用此判断。选角恢复、剩余量回升、仅绘制 HUD 或打开详情均不触发。只由击杀、结算通知推进的进度不额外模拟命令 35。
- `416C55..416D16` 在命令 36 成功后播放 `QUEST_COMPLETE2`，随后才读取奖励类型。普通物品响应在 `416F76..41714E` 依次处理各行，`417153..41716B` 将下标与数量减一比较，最后一行经虚表 +40 取声音。与教学奖励共用物品的 `[move wav]`。任务 101 的金币由 `stackable/gold.stk` 给出 `IRON_TOUCH`，任务 102 的金币后还有腰带 16400，只播放腰带的 `CLOTH_TOUCH`。
- [频道接收](../../crates/protocol/src/lib.rs)先检查应答是否匹配正在等待的命令和任务编号。匹配的 35、36 只交给同步请求方，避免调试版又按 GM 主动推送处理同一帧。其他编号的主动推送仍进入异步队列，通知 21 仍更新角色资料并交给界面。关闭 55 或打开[下一项主线](quest.md)不重播交付声。
- `audio.xml` 的四个任务标签分别引用 `sounds/ui/` 下的 `quest_accept.wav`、`qabandon.wav`、`qcomplete1.wav` 和 `qcomplete2.wav`。运行 `python tools/audio_resources.py` 从本机 Citris-60 的 `SoundPacks/sounds_ui.npk` 增量生成 `SoundPacks/quest_sounds_ui.npk` 与 `quest-audio.json`。升级前核对旧包正文和清单，客户端启动时挂载。原包对比见 `tests/test_audio.py`，离屏事件见 `tests/test_hud_navigation.py` 和 `tests/test_npc_overhead.py`，六项解码混音见 `audio::tests::quest_audio`。

## 物品移动

`94F405` 在拾取时播放 ITEM_PICK，命令 19 成功后 `487221` 通过实例 +40 查移动声音。按 `8DD932` 和 `8D8C3F` 对应的 EQU 与 STK 注册脚本收集非空 `[move wav]`，在原始 audio.xml 中按 ID 取 FILE。当前样本共 47 个不同标签，其中 43 个有声明，5 个 WAV 已在装扮清单中。其余 38 个由维护脚本按引用合并到 `SoundPacks/item_move.npk`，逐条来源见 `item-drag-audio.json` 的 sources。SQUARESWD_TOUCH 对应 `sounds/char/swordman/weapon/sqrSwd_touch.wav`。

原 XML 未定义 BONESWD_TOUCH、ROSARY_TOUCH、STONE_TOUCH、UI_MONEY_DROP。这四项保留在清单的 `missing_roots` 中，播放时按下文的查表失败分支返回。使用 `tools/audio_resources.py` 更新本地清单与增量包，重启客户端后生效。

## 证据来源

使用仓库 `raw-exe/DNF.exe`，映像基址 `0x00400000`，SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。下文地址均为该映像的虚拟地址。用 [audio_evidence.py](../../tools/audio_evidence.py) 从 PE 节表重读导入、虚表、宽字符串、设置表和代码区间摘要，生成 [audio-exe.json](evidence/audio-exe.json)。同版本的 Ghidra 静态分析记录如下。

| 范围 | REA 记录 |
| --- | --- |
| 初始化、阶段音乐、标签解析、页签 | `ev_07ec455cd8dff724c85852a768e4040d8b7a58595ea47c6912119b1f1f230893` |
| 公共分派、样本与流、选角及选图 | `ev_15dc8ace8920fccea44f258eddd9d80215967f75559e65d9cede0adbd857a9c9` |
| 对象、窗口、音量与生命周期 | `ev_ac1417778c5857904327032b9db60bbc38aeea07a6823fa6b6c20ab4f94da3f6` |
| 样本槽、延迟队列、循环与位置更新 | `ev_dca5fc261a7506b33d89ccd38d8cbf4c7cffd1be097633e792ab2f896107b1f8` |
| 选图分派、逐字音、文件名比较与环境坐标 | `ev_4fc3282e7e9cf8d1dd49963150ca1664c7e3ae8cc725f5de9d2b890fdd2b45b6` |
| 随机数、标签属性、字体测量和窗口回收 | `ev_acd5a7ae08655372ee622273e100e7342de322f075754660dba15b0f88223077` |
| 跑步开关、选图条件和无对象组 | `ev_e3fa7defa265177f99b486adeb72335a896d993897c1d13adcbfe9531761ff0e` |
| 虚拟角色移动、地图切换、场景激活、对象播放 | `ev_de042750acea6ff4b66d3d5bf989564566960e858eb9518448c624e34353c305` |

## 静态调用与数据流

| 环节 | 原版地址及观察 |
| --- | --- |
| 设备和资源 | `44DBD0 → BE82A0` 调用 `FSOUND_Init(44100, 32, 0)`，随后查询 `FSOUND_GetNumHWChannels`，音乐槽数为 1。`44DC58 → BE9AB0` 解析 `audio.xml`，`44DCC4 → B81F80` 打开 SoundPacks 资源。 |
| 标签 | `BEB710` 读取优先级、音量修正、循环次数和间隔。音量修正乘 100，时间由秒转毫秒。`BEC410 / BEC690 / BECB70` 对应 EFFECT、AMBIENT、MUSIC。`BECDD0 / BED010` 读取 RANDOM、GROUP 的 ITEM 引用。 |
| 入口 | `4498C0` 过滤空名称，无对象用 `0xffff`。`4A5F60` 携带对象、组与坐标。`BEA100 → BEA420` 查标签，静音时过滤非音乐，按延迟排队或由 `BEA000` 调用虚表偏移 `+8`。 |
| 查表失败 | `BEA139` 调用 `BEA420`，`BEA13E..BEA140` 在返回值为空时跳至 `BEA1C7..BEA1CB` 返回，未进入播放或延迟队列。项目仅对清单 `missing_roots` 中经原 XML 核对确无声明的名称采用此分支。XML 有声明且清单记录原包缺样本的唯一 EFFECT 或 AMBIENT 走下文的空样本分支。其他漏挂载或未登记的请求仍报告错误。 |
| 音效 | `BEBE50 / BEC090 → BE8A90`，在 `BE8C77` 调用 `FSOUND_PlaySoundEx`。环境声位置见 `BEB4C0`，听者横坐标见 `55023C`。`BE90D0` 按横向距离调整音量及声像。 |
| 背景音乐 | `BEBF10 → BE9080` 检查现有流，`BEC01F` 使用 `0x80002` 打开流，`BE8670` 管理旧流和新流，调用 `FSOUND_Stream_PlayEx` 并设置时间与优先级。 |
| 组合和循环 | `BEB950` 从 1 到 100 按声明顺序累加概率，`BEBA70` 展开组合及 ITEM 延迟。`BEB600` 处理下一次播放。未指定循环间隔时值为 -1，0 表示无等待，有限次数包含首次。 |
| 更新和停止 | `44B725 → BEA360 → BEA200` 推进延迟请求。`449910 → BE94A0` 按对象和组取消活动声音及等待项。 |
| 场景 | `44536D → 584E40 → 584930` 的 CNRDBgmPlayer 回收旧组。分支 0 读取 `M_CHARACTER_SELECT`，分支 10 在 `584ADF` 依次读取地图声音列表。频道入口另见 `B0C19E`。 |

### 分别设置两路音量

`CFD4D0` 和 `10591EC..1059200` 给出的两路最低值为 0、30，最高值与默认值均为 100。`B2D979` 使用选项 11 和 12，对应 `SOUND VOLUME` 与 `MUSIC VOLUME`。设置入口为 `A1ABF0` 和 `A1AC40`。音效基值由 `BE8390` 计算为 `(v - 100) × 100`，背景音乐由 `BE87B0` 计算为 `max(-10000, (v - 115) × 100)`，音乐最低档暂停并保留流位置。音量修正和距离衰减合并后，整数音量为 `(clamp(value, -10000, 0) + 10000) × 255 / 10000`，向下取整。默认档的音效为 255，音乐为 216。

在 Rust 里通过 `SceneAudio::set_volume(Volume { effects, music })` 提交两路设置。低于音乐下界的输入按最低档处理。本次未新增设置窗口或持久化文件。

### 距离、声道和循环

- `BE8D70` 在开始播放时扣除 `2.5 × |初始横向距离|`，截断并限制到 −10000 至 0 后写入槽基值。修改音效音量走 `BE8390`，此时按当前距离的 3 倍重算。更新循环 `BEA29A → BE90D0` 传入槽首地址，`BE9178` 读取同一基值，另扣 `2.5 × |当前横向距离|`。加 10000 后乘地址 `EF18E4` 的单精度系数，再截断到设备音量。声像见 `BE91C7`。无坐标音效沿用起播音量。
- `BE8AB1–BE8C09` 先找第一个空槽。满槽时以新声源的绝对距离为下限，扫描旧槽的**有符号**位置差，取最大值，平局时取最后一个。没有候选就丢弃新声源。替换不触发旧样本的完成回调。XML 的 `PRIORITY` 存在于标签中，这段比较取自槽位置字段。另有 `BE8D30` 设置 FMOD 通道优先级。
- `C5D24C` 返回 15 位随机数。标签音量浮动、延迟、概率和环境横坐标分别见 `BEB3C0 / BEB600 / BEBA70 / BEB950 / BEB4C0`。取余前只有 0 至 32767，因而 `RIVER_LOOP` 的 `X=700`、`XRANGE=700` 得到约 0 至 32.767 的坐标。`LAUGH` 的下一次等待区间为 0 至 27767 毫秒。项目用独立的音频随机状态，未同步原进程其他系统的随机数消耗。
- `BEB600` 的有限循环包含首次播放，父标签重新分派时保留已播次数。加载时沿 ITEM 检查缺失子项与循环引用，包括带延迟的边。

### 城镇过门与背景音乐

`584970 → 449910 → BE94A0` 按组回收旧地图的短音效和延迟任务，保留独立音乐流。`584ADF` 依次提交新地图的声音标签。`BEBFB1 → BE9080` 检查当前音乐流和活动标志，经 `544B80` 比较两个标签的文件名。相同文件走 `BEBFBA` 返回，跳过关闭与打开流。不同文件走 `BEBFDA`，已有流时在 `BEBFF2` 关闭，随后在 `BEC01F` 打开新流。

`tests/test_audio.py::AudioTests.test_original_map_music` 在隔离的 x86 内存中执行停组和文件比较分支，替换 `FSOUND_StopSound`，未执行实际设备播放。Rust 的 `hendonmyre_gate_music` 按赫顿玛尔 TWN 和 MAP 的门从区域 5 经 2、0、1 折返 0，再进入 4。街道共用 `M_HENDONMYRE`，过门后逐样本对照连续播放结果。酒馆使用 `M_TAVERN_01`，改与这首曲子的开头对照。

### 地下城换房与随机音乐

通知 29 的[普通房间切换](dungeon-transition.md#普通房间之间的切换)经 `B18C34 → 494520` 装入地图，`B18C44 → 5504B0 → 550591 → 54A070` 安装当前地图。`BE93E0` 停止短音效、清理延迟队列，`BEAF70` 经 `CA2F36` 调用 `FSOUND_Sample_Free`。音乐槽独立保留。`54A0A2` 清除 +44 标志，`550254…550299` 在满足场景条件后对编号 10 调用 `584D80` 和 `584CD0`，再置位 +44。编号 10 生效时 `584D5B → 584930` 走 `584A65` 的 MAP 声音列表分支。没有声音声明时不提交新曲目。

`BEA090` 调用标签虚表 +8。`RANDOM` 的 `EF1AB8 → BEB950` 按概率选取 ITEM，经 `BEBA60 → BEA100` 重新查表。`MUSIC` 的 `EF19F4 → BEBF10` 按上述文件比较决定是否换流。幽暗密林的 `RM_FOREST` 只有一个权重 100 的 `M_FOREST_01`，领主房直接声明 `M_FOREST_02`。暗精灵墓地的 `R_DARKELF_AMB` 也只有一个音乐子项 `DARKELF_AMB`。

`test_dungeon_random_music` 在隔离内存中替换线程局部存储和标签查表，核对原随机选择、子项名称指针与两次虚表分派。`test_original_map_music` 另核对 `BE93E0` 后同文件与不同文件的分支。Rust 的 `dungeon_room_music` 回放幽暗密林通知 28、29 和 30，按迷宫格检查建房、折返复用以及相邻格共用 `210.map`，静音音效后逐样本比较普通房和领主房音乐。`dungeon_music_without_new_file` 单独检查同文件不同标签、没有声音声明的 `mirkwoodfrost/h1407.map` 和退出到空界面。以上未测原客户端联网时的实际扬声器输出。

## 控件和角色

原版多个业务处理函数直接传入标签。通用控件在成功交互后调用 [SceneAudio](../../crates/client/src/audio/interaction.rs)，页面可以用 `Scene::set_button_audio` 设置专用标签，或关闭默认点击声并在业务确认后发声。普通按钮、勾选、单选、列表与组合框复用 `CLICK_BUTTON2` 是本项目的公共绑定。尚未证实每种原版控件的基类都自动发出该声音。程序赋值、禁用、拖出后松开和重复选择同一页不会触发对应的切换音。

| 交互 | 原版标签与地址 |
| --- | --- |
| 登录操作、创建、删除、职业与确认 | `CLICK_BUTTON2`，`AC3294 / AC32D4 / AC3307 / B14387 / B143EC / B14927 / B14A6B / B14E9E / B14F4A` |
| 返回或退出、进入游戏 | `CLICK_BUTTON3`，`B14FE2 / B148A8`。进入使用 `CLICK_BUTTON4`，`B13273 / B14838` |
| 改变角色槽位 | `SELECT_CHARACTER`，`B12F7C / B14687` |
| 创建与删除成功 | `CHARACTER_CREATED / CHARACTER_DELETED`，`410F20 / 411085`。本项目只在对应请求成功返回后生成，普通角色列表刷新不触发 |
| 页签与滚动箭头 | `TAB_SELECT / SCROLL_ARROW`，`94E0B0 / 9EA687` |
| 窗口开关 | 常驻窗口 `WINDOW_SHOW` 见 `9534E0`。拍卖竞价窗口在 `960D8E / 960D9E` 调用 `CLICK_BUTTON2 / WINDOW_CLOSE`。物品栏和个人信息的通用绑定仍属项目处理，不能据此确认所有弹窗都这样发声。 |
| 选图 | `444353 / B2261C` 对应 `MAP_APPEAR / MAP_DISAPPEAR`。`B26150` 开场满 1100 毫秒才查询悬停和处理输入。`B26213` 只对新移入的非选中项播放 `MOUSE_OVER`。点击非选中项经 `B23520` 尝试选择后在 `B262EE` 播放 `MAP_MOUSEOVER`，即使等级不足也不跳过声音。`B25D00` 在最后十秒的数字变化时播放 `MAP_COUNTDOWN`。 |
| [进入地下城](dungeon-transition.md) | `B26370` 在确认提交成功后播放 `MAP_SELECT`。`B2288A` 在处理首房通知 29 时播放 `CLICK_BUTTON2`，通知 30 经 `42B2C4 → B2261C` 播放 `MAP_DISAPPEAR`。副本音效与音乐经 `dungeon-audio.json` 与基础清单共同挂载。 |
| 城镇门对话 | `A11B29` 启动无对象第 5 组 `WRITE_CHAR_LOOP`。`A128DE` 停组，`A128EB` 请求 `LETTER_FADE_IN_01`。控件重建不重启声音。自然完成或提前展开只播一次结束音，中途取消只停组。窗口字体与字号见[字体证据](ui-fonts.md#npc-对话框)。 |
| 动作测试与双角色测试 | 起跳、落地见 `4CB388 / 4CB5B9`，走路组 1 见 `4CC430`，跑步组 16 见 `4E8FFE`。角色现有的具名声音和对象 Sound 指令交给同一处理器。重建对象清掉原对象的声音 |

六职业普通攻击、跳攻、冲刺攻击、初始技能和受击声的来源、出声时机和打包方式见[初始角色的战斗声音](combat-audio.md)。

角色构造函数 `4E563B` 将偏移 `+2D90` 置为 1，魔法师在 `735DA3` 清零。`4E8F9C` 在运行分支判断此开关。六职业双击右方向键的动作回放中，除魔法师外其余五职业各启动一次第 16 组。

界面 ANI 的声音与原业务事件分别交付。客户端通过已有的服务端响应确认角色变更和地图切换，播放和音量仅在本地处理。当前登录与注册页未指定 BGM。选择和创建页播放 `M_CHARACTER_SELECT`，赛丽亚房间读取 `M_GATE_NEW`，艾尔文防线读取 `M_FOREST_TOWN` 与 `G_ELVENGARD`。

[城镇组队](party.md)的角色菜单使用 `COMMAND_SHOW`、`COMMAND_SELECT`，名册增减使用 `PARTY_JOIN`、`PARTY_LEAVE`。这四个标签共用三个 WAV，随音频脚本生成的 `party-audio.json` 和 `SoundPacks/party_sounds_ui.npk` 装入。菜单重绘和移交队长不重放成员进出声。

## 城镇、地下城和决斗场的脚步声

* 城镇使用 CNRDVirtualCharacter。4B711E 经虚表 +1D4 进入 4B2A10，4B3037 读 +25C 和 +260 两轴方向。普通移动切到 +1F0 时才调用 +118，回到 +1EC 时经 +11C 停第 0 组。4B338E 从当前城镇场景 +7C 取城镇编号，从 +80 所指对象首字段取区域编号，写入点见 B21408 和 B2148C。`town/town.lst` 的 5 是斯顿雪域，`town/stormpass.twn` 的 1 是门内区域。5 号城镇除区域 1 外使用 R_WALK_SNOW_LOOP，其他普通区域使用 WALK_STONE_LOOP。两端各自依据虚拟角色的实际动作播放，转向和重绘不会重启。
* 战斗角色走 4CC414 和 4E8F9C。对象 +60 返回的环境经 +114 找到场景，+94 → +78 为地下城编号，+40 → +50 为地图编号。首房、换房、复活、队友、地图 APC 和召唤 APC 均从当前房间取值。决斗战场没有地下城编号，待机酒馆直接加载 MAP。对端沿用已有动作与位置同步，不另发音效报文。
* 8EE374、8EE392、8EE3B2 把 MAP 的 `[shadow type]` 写入 +1E0，491379 将其传给 CNRDMap +210。新场景激活时 44463D → 444651 → 93F950 写 1163498，只有画质 2 保留 `[mirror]`，`[more darker]` 不受该条件影响。原版选项 9 见 B2D92A，自动画质见 BB7E30。场景内换图则经 54A070 直接取 +210，见 B1CE79、B1D82A 和回房的 B1C082。项目复用同一帧的画质档位。
* 对象 +118 经 4A5F60 → BEA100 播放，+11C 经 4A5FC0 → BE94A0 停止。项目按角色身份和声音组回收正在播放与延迟中的子项。同图退席、转观察和 APC 消失也结束对应脚步声。

| 入口 | 按原版先后顺序选择 |
| --- | --- |
| 步行，第 1 组 | 4CC428 先判断倒影值 1，使用 G_WALK_FLOOR_LOOP。地图 50019 或地下城 40、41 使用 R_WALK_SNOW_LOOP。地下城 11 至 26、31 至 35、50、51 使用 WALK_STONE_LOOP。其余使用 WALK_SOIL_LOOP。 |
| 奔跑，第 16 组 | 4E8F9C 先检查 +2D90。地下城 40 或地图 50019 使用 R_RUN_SNOW_LOOP。其余读取当前重量，阴影值非零使用 G_RUN_FLOOR_LOOP。普通地面按小于 60000、小于 100000、其余依次使用 RUN_STONE_LOOP、RUN_SOIL_LOOP、RUN_GRASS_LOOP。 |

4E563B 的公共角色构造启用奔跑循环，735DA3 的 CNMage 构造清零。魔法师的普通 Dash.ani 未见独立脚步帧音，保留城镇移动和战斗步行，奔跑时不强行播放第 16 组。原 `audio.xml` 中 RUN_STONE_LOOP、RUN_SOIL_LOOP 和 RUN_GRASS_LOOP 都指向 `pub_run_01.wav`，标签不同也可能听起来相同。

`test_audio_review.py` 对照原城镇和阴影指令、六职业动作及九个标签的离线混音。`test_character_entry.py` 和 `test_character_ground_motion.py` 对照原动作入口和优先级。`test_town_presence.py`、`test_dungeon_session.py`、`test_pvp.py` 分别覆盖街道双客户端、洛兰、待机酒馆、九张对战地图和雪地对端启停。未做原客户端联机录音比对。

## 素材与复核

配置本机 Citris-60 并准备好 `dnf-client/Script.pvf` 和现有界面、角色素材后执行以下命令。已有同名音频文件须逐字节一致，脚本不会覆盖差异或写入原客户端。

```text
python tools/audio_resources.py
python tools/audio_resources.py --check
python tools/audio_evidence.py --check
cargo build --locked -p dnf-client -p dnf-tools -p dnf-server --bins
python -X utf8 tests/test_audio_review.py -v
python -X utf8 -m unittest discover -s tests -p test_audio.py -v
cargo test --locked -p dnf-client --lib audio:: -- --include-ignored
```

[打包脚本](../../tools/audio_resources.py) 从 TWN 引用的 MAP 的 `[sound]`、控件与动作标签递归选取 ITEM。保留原 `audio.xml`，在 `dnf-client/audio-resources.json` 登记 82 个标签、11 首 Ogg、9 个重新打包的 NPK，合计 57 个 WAV。整份 XML 有 7123 条顶层声明，包含重名项。`BE9DC0–BE9E08 → BEA420` 查询已登记的哈希节点，已有记录时销毁新对象，首条成功登记生效；节点 `+10` 是记录指针，并非标签的 `LOOP_DELAY`。打包器与运行时共用这一顺序，重复组的 ITEM 不进入先前的组。诺伊佩拉召唤物的 `SHU_DIE` 因而使用 XML 首条 `sounds/char/wizard/effect/shu_die.wav`。原指令十二组查表/注册门、真实 XML 消费者和实际样本混音见 [noirpera-ador.json](../pvf-script/evidence/noirpera-ador.json)、`test_audio.AudioTests.test_noirpera_duplicate_registration` 与 `noirpera_audio_doll_duplicate_sample`。

WAV 音效支持 44100 Hz 单声道 PCM8/PCM16、双声道 PCM8 和 22050 Hz 单声道 PCM8。`BE82D1` 设置的 44100 Hz 是混音频率。Citris-60 的 `SoundPacks/sounds_mon_act2.npk` 中，`drgm_die.wav` 和 `drgm_jail.wav` 的 RIFF `fmt ` 均声明 22050 Hz，分别有 31021 和 24255 个采样。两者在项目包中与原包逐字节一致。混音时偶数帧取原值，奇数帧取相邻采样的均值，最后一帧保持末值。播放游标和结束时刻按混音帧计算，分别输出 62042 和 48510 帧。

两塔在 `ACC513` 调用 `R_EVILTOWER_UI_OPEN`。原 `audio.xml` 按 35、35、30 的权重抽取三个 `EFFECT`。前两项是单声道，第三项 `sounds/ui/eviltower_ui_open_03.wav` 是 44100 Hz 双声道 PCM8。原包与 `finale_sounds_ui.npk` 的第三项 SHA-256 均为 `8e18860581ef82ba6cde0c9446081d19b8b1c43fc885cea24c5a07577cb46c07`。其 `data` 有 23460 字节，每帧按左、右排列，首个非静音帧下标为 9。索引、起音缓存、后台读取与混音都按 11730 帧处理。由 `test_tower_wave_formats` 比对原包，`tower_stereo_effect` 检查抽签与完整混音，`realtime_wave_handoff` 检查预读交接，`silent_device` 在设备回调中检查信号并向扬声器交付静音。

音乐为双声道 Vorbis。44.1 kHz 音乐直接混音。`vilmark.ogg`、`vilmark_boss.ogg`、`odesa.ogg`、`odesa_boss.ogg` 和 `grozny_boss.ogg` 的原版文件头声明 48 kHz。按原采样率解码，复用设备输出的线性插值，在 44.1 kHz 混音时钟上保留跨包相位。源文件不转码。音效和音乐的线性插值均未验证与 FMOD 逐样本相同。

原 XML 中 `EXPELLER_ALIVE_01/02` 声明的 `expelleramb_alive_01/02.wav` 在此版本全部原 SoundPacks 索引中均不存在，不能用名称相近的其它样本代替。`BEC410` 保留 FILE 声明，实际 `BEA000 → BEBE50 → BEAD70` 取得空样本时结束该次请求，不建立播放槽。来源维护器明确记录的缺失叶子因此保留标签和原组权重，失败请求不重抽、不循环，也不阻断声音库；漏挂载的其它声明仍报错。证据包含原 XML 摘要、全部声音包摘要及四组原请求链执行。

原 XML 将 `LETTER_FADE_IN_01` 指向 `sounds/ui/letter_fade_in_01.wav`。当前 Citris-60 的 SoundPacks 未找到该文件。按用户明确授权，清单的 `sample_overrides` 将这一项指向同包的 `sounds/ui/letter_fade_in.wav`，保留原始文件名与正文。没有证据表明两个样本的听感完全相同。升级先前 80 标签的本地输出时，将 `dnf-client/audio-resources.json` 和 `dnf-client/SoundPacks/sounds_ui.npk` 移到备份目录再生成。原客户端目录不变。

[新增复核](../../tests/test_audio_review.py) 仅调用 `audio::tests::review_` 前缀的 Rust 用例。Python 在私有 x86 内存分段执行 `BE8D75–BE8DBA`、`BE9178–BE91B6`、`BE91C7–BE91E7`，给定起始和移动后位置差、设置档位及音量修正，比较 180 组基值、音量与声像。声像在边界分支前读取后按原上下限截取。结果保存在 `artifacts/review-sound/spatial.json`。另用临时账号回放选图时间边界、锁定项目、对话提前展开与取消，独立核对原包与重打包的两个 WAV。

[Python 测试](../../tests/test_audio.py) 核对原始正文、Rust NPK 目录、登录到角色创建、删除和城镇选图的真实回环会话，并在独立 x86 内存中执行原设置函数。两个 FMOD 导入替换为参数记录器，零位置差、零标签修正下比较 101 个输入值的两路结果。音乐输入先限制到原设置范围。

[Rust 测试](../../crates/client/src/audio/audio_test.rs) 检查解码、混音、重叠、曲尾重开、静音恢复、分组停止、控件边界和 ANI 事件交付。显式包含忽略项时，设备测试分别提交 `CLICK_BUTTON2` 和 `M_CHARACTER_SELECT`，在本机默认设备的回调内检查重采样后的非零信号，再把送给扬声器的采样清零。选角音乐开头约 1.09 秒为源文件自身的静音。

## 实现边界

- [设备层](../../crates/client/src/audio/device.rs) 使用 CPAL。混音线程生成 10 毫秒立体声块，回调线性重采样。设备缺失或资源验证失败会向标准错误报告，界面仍可运行。设备回调不读取文件。音乐保留压缩正文并逐包解码。
- Windows 的压缩音乐与字体复用只读文件映射，仍完整核对清单 SHA-256。当前已验证的 44100 Hz 单声道 PCM8 音效保留原始 8 位样本，混音时才执行 `(sample - 128) / 128` 转换。样本个数、循环边界、增益和混音顺序保持原值，避免原先四倍大小的常驻浮点副本。
- [音频资源读取](../../crates/client/src/audio/streaming.rs)在启动时核对 NPK 和 OGG 的完整摘要，检查 WAV 格式。实时播放用[两个独立线程](../../crates/client/src/audio/prefetch.rs)分别准备音乐和音效。切曲时先复核新 OGG 并建立解码器，就绪后的下一个混音块接管。准备期间旧曲继续，取消或过时的结果随请求丢弃。同曲续播和自然循环复用当前曲目。移动端安装目录沿用只读映射的约束。
- 各 WAV 保留开头到首个有效采样后 100 毫秒的原格式采样。Android 实测可连续请求约 91 毫秒的输出，额外保留 100 毫秒起音。半速 PCM 额外保留插值边界。短音不再访问文件，长音在播放起音时由后台线程按原偏移读取整条、复核 SHA-256 并交给混音器。切换时使用原采样游标。音效缓存按最近使用顺序保留最多 8 MiB，预算以整条 WAV 计费，不包括常驻起音、仍在播放的引用、音乐解码器或设备预混块。离线逐采样测试同步读同一索引。
- iOS 与 Android 暂停时释放设备，保留音乐与持续循环，清除上次播放的单次和延迟音效。恢复时重新协商输出格式并预混。Android 失焦、平台挂起、设备错误与回调停止都可触发相应的设备处理。按实际回调帧数调整预混量，短缺时额外预混并在稳定后退回。移动端仅在开流和断流边界平滑一毫秒，正常输出保持原重采样。
- 设备日志的 `missing` 为混音块断供的设备帧数，`max_callback` 为最大回调帧数。设置 `DNF_AUDIO_PROFILE=1` 后退出时的 `late_samples` 为起音播完仍未接到后续数据的音效次数。两者需分别检查。极端慢读时不会阻塞混音或补播过期采样，超时区间会缺音。以上均为项目性能策略。
- 目前用 32 个软件音效槽。原版还查询硬件通道。软件混音、声像曲线、位置更新时间和重采样与 FMOD 的逐样本等价性尚未验证。实际扬声器、蓝牙和不同设备的插拔仍需分别验收。
- 当前使用 GROUP 子项延迟和标签循环间隔。`BEB710 / BEC410 / BEC690` 未见独立 EFFECT 或 AMBIENT 的首次 `DELAY` 读取，未据此额外叠加等待。环境声仅处理横向位置。
- 本次没有运行原客户端同步录音或听感对比。完整职业语音、所有技能与打击声音、NPC 语音、联机战斗声音同步和其他平台的实际设备仍未验证。

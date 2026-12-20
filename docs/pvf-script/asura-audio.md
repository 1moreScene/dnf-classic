# 阿修罗的声音事件与播放

本地 Citris-60 的 DNF.exe SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`，Script.pvf 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。动作、伤害和对象数据另见[刻印和鬼印珠](asura-runtime.md)及[两种波动阵](wave-area.md)。本页的 ANI 帧号从零开始。

## 对象、声音组和播放时间

剑士的虚表 DF1844、鬼印珠 D7571C、邪光波动阵 D73644 和不动明王阵 D6618C 均以 +118 调 4A5F60，空名称或对象 +168 关闭时跳过，否则把标签、对象、分组和位置交给 BEA100。+11C 经 4A5FC0 调 BE94A0 停组。494FAF → 7A2940 → 7AB040 → 7A8BD0 给地图剑士 APC 装入 DF1844，同样消费技能和动作声音。角色与 APC 复用 `SceneAudio::actor`，同号的 APC 按角色域及对象号组合，单人离场只结束对应循环组。两端按状态、物件和命中通知分别产生声音，没有新增声音报文。

4A8B07、4A8B24 分别对主动画及每个附层调用 AD8290。AD830D 检查当前帧 +74，AD8329..AD833A 通过 +118 以组 −1 提交声音并写标记，AD83A7..AD8402 清理其他帧的标记。角色已有的动作声音和攻击回调保留各自入口，附层及被动对象以当前动画实例的 `take_frame_sound` 读取 ANI 的 `[PLAY SOUND]`。相同帧重复更新只播一次，离开后再进入可以再播。不补发跳过的附层声音帧。

## 波动刻印、鬼印珠和杀意波动

| 入口 | 原版行为 |
| --- | --- |
| 79EA43、79EA56 → 79FA76 | 技能 47 进入准备动作依次播 SM_WAVE_CARVING、WAVE_CARVING_GET。 |
| 7829C0 → 5CB4C0 → 5CB130 | 通过已学等级、模式和枚数检查后进入模式 2，5CB304 播一次 WAVE_CARVING。生成器 5CADE2、修罗邪光斩满蓄出手 799C01、裂波斩抓取确认 7978EC、格挡飞行物的受击段 794057、装备技能回调 5A96FB 共用此入口。格挡在 794021 先播 SWD_GUARDED，满蓄在 799C3E 后播 SM_SURA_JINGONG。 |
| 5CB426..5CB47B | 模式 1、2、3 共享 WAVE_CARVING_LOOP，组号 14。只在进入或离开该集合时启动或停止。第一个印先播追加声再启循环，连续取得不重开循环。 |
| 5CB6D5、5CB314、5CB380、5CB737..5CB767 | 自然消退一批进入模式 3，每批一次 WAVE_CARVING_END。该模式经过 400 加 200 毫秒且 Remove 动画完成后才退回模式 1。没有剩余印时释放附加对象并停循环。 |
| 77D599、5CB5E0、77D604 | 鬼印珠吸印为模式 4，不动明王阵出手为模式 6。两者直接停组 14，均不经过自然消退。吸印读条遭打断，5CB60B 回模式 1 恢复循环。 |
| 78B766..78B7A6 | 鬼印珠角色动作帧号达到 4 后，+3C73 保证 GHOST_BALL 与 SM_RETURN_DISK 各播一次。4A8E70 在两个声音之后判定创建权，15h 创建不能再次触发出手声。 |
| 13h、944433、944890 | 20032 的 `AttackInfo/ReflectGuardBead.atk` 声明 `[hit wav]` 为 BECK_HIT，20048 的 `ReflectGuardExplosion.atk` 为 FIRE_EXPLOSION_CREATE。普通命中与 STUCK 分流。重放同一命中被拦截时不重复播放。 |
| 79FA6D、5C2A84、5C3265..5C32BC、5C2B66 | SM_KILL_WAVE 随角色施放。杀意波动安装时启 KILL_WAVE_LOOP 组 7，进入范围的敌人数由零变为正时启 QUAKE_WAVE_LOOP 组 8，降为零时停组 8，关闭技能停两组。5C2B1D 的 SM_GHOSTSTEP 有本机角色身份判断。 |
| 5CA5F0、5C25A0 | 换房后按有效的刻印模式重启组 14。持续中的杀意波动重启组 7，并清除旧房敌人在场标记，组 8 按新房扫描结果处理。 |

## 后续技能

- 无双波在 7971B9 播 SM_MUSSANG_START。无目标时 79731A 播 SM_MUSSANG_WEAK，788F6F 在动作第 1 帧播 MUSSANG_ATK_01。有目标时 7973A4 与 788F7E 各调用一次 MUSSANG_ATK_02，不能按声音名去重。
- 79667D、796692、7967EF..796831 负责邪光波动阵的语音、闪光、武器、挥击及落地。648309 的 BUDD_LIGHTBALL 属于成功创建的 20021，648230 另播 R_GHOSTRUN_HIT。空放时没有这两项物件声音。
- 79F08A、79F2FD、799B04、64CE41、64D6B1 分别负责不动明王阵起手、组 24 的 BOODONG_CIRCLE_LOOP、收招语音 SM_BOODONG_EXLPOSION、旋转和爆炸。对象各自拥有声音，793363 后的退出分支停组 24。
- 暗天波动眼的 `Wing1.ani` 第 0、6 帧分别播 A_WING_CREATION、DRAWING_SWORD。20057 的 `WheelAppear.ani` 第 0、2 帧分别播 A_WHEEL_CREATION、A_WHEEL。64B252、64B2EB 在 24 组眼睛与光芒中分别调用 AD8290，`FinishEyeLight.ani` 第 0 帧为 A_EYE_FLASH。各实例在 SD 指定的延迟后独立进入该帧。64B30C 之后才到下一组。

## 资源与验证边界

`tools/common_skill_resources.py` 的 `swordman_audio` 从 CHR、ANI、ATK 和原代码的明确调用收集标签，`dnf-client/swordman-skill-audio.json` 记录 audio.xml、重封 SoundPacks 的 SHA-256 及引用表。上述标签在已有包中，本轮不需要替换声音文件。场景收到动作与技能通知后，`AudioProcessor::apply` 按 XML 类型展开标签，`mix` 从资源样本产生浮点立体声，停组同时清理活动声道与待播放项。

`python tests/test_asura_audio.py` 使用本地 EXE 指令验证模式转换、第 4 帧、重复帧、换房、附层帧标记与资源散列。Rust 用例覆盖真实技能输入、双端状态与被动对象通知、十次命中和重复包、同名多次调用、各实例声音数量及场景消费。混音检查单独读取对应样本并验证存在非零输出。原版联网时序、硬件播放响度和玩家实际听感尚未做同场录音对比。

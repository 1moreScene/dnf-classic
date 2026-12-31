# 女机械师的素材与 G-0 绘制

本机 Citris-60 的原始 Script.pvf 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。下列地址为 PE32 虚拟地址，`raw-exe/DNF.exe` 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。工作区的 `dnf-client/Script.pvf` 已有宽屏修改，逐文件对照本次引用的原始脚本。材料均来自本机客户目录，原 NPK 未修改。

## 入口与引用

[角色、锁定、收发和攻击](at_mechanic.md)、[标记](at_mechanic_marks.md)、[G 系改装和 G系扩张](at_mechanic_gseries.md) 分别记录技能入口和判定。图形路径不分配伤害次数，画质、视口和绘制频率不改变锁定额度。下列路径相对 `passiveobject/character/gunner/`，MOB、CHR 和技能另列目录。

| 技能 | 读取者与实际资源 |
| --- | --- |
| 63 空战机械 : 狂风 | 7114AD 选择 60041 `monster/gunner/robot/tempesterat.mob`。7D0EB8 的 EffectGunShoot 和 MOB 的 Body、Effect、ATK 从该目录加载。22224 的 ETC 0 是 GunBulletAT，22225 的 ETC 4 是 MissileAT。后者的图集与共同装载的机械师清单复用。 |
| 79 G-1科罗纳、80 改装 : G-2旋雷者、81 改装 : G-3捕食者 | 718877…718BAB 选择 FG_G1、FG_G1_1、FG_G2、FG_G3。22247…22252 的 `g1.obj`、`g1bullet.obj`、`g2manager.obj`、`g2.obj`、`g3manager.obj`、`g3.obj` 及各自的 ANI、ATK、PTL 见[共用对象](gunner-mechanic-gseries.md)与 `gunner-mechanic-resources.json`。技能等级列读女枪表。 |
| 83 拦截机工厂、96 改装 : G-0战争领主 | `etc/ultimateskillcutscene.etc` 的 job 5 两条记录均引用 `etc/ultimateskillani/atgunner_mecha.ani`，图集由 `skill-cutscene` 提供。此表的引用不单独触发插图。 |
| 91 机械师布甲专精、95 G系扩张 | 两份 SKL 的图标从 `skill/atgunnerskill.lst` 反查，图集为 `sprite/character/gunner/effect/skillicon.img`，由 `skill-quickslot` 提供。本次未找到让这两项自行创建攻击对象的证据。 |
| 96 改装 : G-0战争领主 | 7139D5、713A63 选 `character/gunner/atgunner.chr` 的 ETC 62、63。713AC9、713B0F 额外挂载 LockOn1、2。72AF50、6693D9 创建光标。5D33CF、5D3411、5D3C62 选择 LockOnMark、Full、Appear 三组各三份。6FE16D 播 FG_G0_CHANGE。 |
| 22269 CNG0 | 610710 → 601B60，虚表 D8098C。读取 `g0.obj` 与 `AttackInfo/G0Gatling.atk`。ETC 0 是 GatlingHit，668920 的 GatlingHitEffect 是命中表现。 |
| 22271 CNG0Missile | 601DE0，虚表 D80D24。读取 `g0missile.obj`、`AttackInfo/G0Missile.atk`。主体 Missile1、ETC 0 Missile2，ETC 1、2 空中爆炸，3、4 落地爆炸。 |
| 22272 CNG0Laser | 601EE0，虚表 D810BC。读取 `g0laser.obj`、`AttackInfo/G0Laser.atk`。ETC 0…4 依次为 LaserExp1…5。飞行用的 Laser1…5 由 66A3BF 另行指定。 |

三份 G-0 OBJ 没有 ACT 引用。+238 调本机类切换状态，+194 更新时间与位置。4FA3A0 发送定点物件，94500B 读取 15h 附加区，状态、直击、注销分别走 05h、13h、17h。控制方决定新增子物件，观察方只消费登记的对象和阶段。具体载荷、原始脚本列、受体控制端结算和未覆盖条件以[技能证据](at_mechanic.md)为准。

## 本体的动画和粒子

- 668D90 → 669010…6690D4 安装 ETC 5…9，层号为 1、2、2、2、2。5 保留至从状态 2 转入 3 时卸下，6…9 在播放结束时自动卸下。66C5F2…66C7E4 在槽 5 的帧序号达到 28 后执行一次，槽 10…16 的层号为 5、5、5、5、6、7、7，偏移为 (0, −110)。槽 17…28 同偏移，奇数在 5 层，偶数在 −1 层。66C760 和激光爆炸处 66C24C 都读 D49950 的双精度 π/180。AD8EB0 设置十二等分方向及各自的随机偏角，ADB2A0 另定位每层的起始时间。66C85D 检查 5 的动画结束位。
- 668DFC…668E65 解下 5…9。668ED2…668F6E 为槽 1…4 装配 2、1、3、3 层。668930 使槽 29 与槽 1 同相位。668A0F…668A80 对 30…37 各取实际 ANI 时长，分别随机定位时钟并调用 ADDAC0。66C978…66CA33 重新挂上地面层时保留超出整段时长的余量。66B1C0…66B2D2 按导弹轮次模 3 选择槽 38…49，DC0274、DC028C 为两组枪口坐标。668FA2…668FE7 的两只 B2FA40 计时器分别从 0 和 280 毫秒开始，间隔 200 毫秒，各四次。66CB77…66CD53 以 DC02A4、DC02E4 控制槽 50…67 的起始、蓄光和闪光。66BBB0…66BCF5 才在真实发射时替换对应层。668E91…668ECD 将 68 作为 −1 层加入并播放 EXTRUDER_READY，1…4 随本体一同升空。离场时长由物件逻辑决定。
- 66B089…66B0E8 在 +80 取实例后执行 4BA080(3)，本体槽为 52、56、59、63、66 和 13…16。66A409…66A42A 对激光的 ETC 0…2 同样执行。4A5DB0 的 +CC 方向查询先读运动块指针所指的 +34，再按空指针分支取 +3C。66B083 的 +A8 是 4084D0 写对象字段 +CC，不是上述方向读取。左右朝向由当前 motion.right 传入，54A6C0 → BBC420 的双轴展开由公共绘制器处理，未复制命中对象。
- 66B119、66B177 分别取 `Particle/G0GatlingShell1.ptl` 和 `G0GatlingShell2.ptl`。668A82…668B2D 以本体朝向为正，原点分别为 (−35, 0, 86) 与 (70, 0, 114)。66C91B…66C976 驱动两个发射器。66CA39…66CB3D 的扬尘用 44ED03 的 `common/commoneffect/particle/dustdownlarge.ptl`。三者都声明 `[object type]` 为 `[animation]`。弹壳、扬尘复用 MotionEmitter 和 ParticleScene，668B50 停止新弹壳和组号 10000 的 G0_GUN_LOOP。已出生的粒子按 PTL 自己的重力、落地规则与寿命消失。
- 视觉入口为 [visual.rs](../../crates/game/src/passive_object/at_mechanic/visual.rs)。附层身份由独立剪辑区分。相同 ANI 路径的不同 ETC 不共享播放时钟。4A8B07、4A8B24 从主 ANI 与附层各消费一次当前帧的声音。图层交给 MapScene 的地面及普通物件队列，ActorView::draw_object 排序后同步给 Scene。

## 两种飞行轨迹和镜头

1. 66B669 按 114F90C 跳过最低画质。66DA50 构造 CNDrawFootprint，虚表 DC0590。66B6E7、66B73F、66B797 从 `Animation/Tempester/MissileSmoke1…3.ani` 各注册一个样本，间距均为 35。669120 在普通绘制遍调用 63C860。+C 为 471260 空操作，+10 为 87F570。87F5CE…87F5FB 按 X 与 Y−Z 的投影距离严格大于上一间距才添加一笔。87F630…87F656 按模板数随机，87F80F…87F91E 对三轴分别线性插值后截断。+8 为 87E3B0，按结束位停用旧层后调用 87E210 逆序提交。绘制入口不检查状态 2，析构 601EAC → 668B90 才释放。66B68E…66B69C 的第六个参数为 0，87E1B0 将它写至 +78 用作首点角度。Rust 与Stinger 共用 [CNDrawFootprint](../../crates/game/src/passive_object/launcher_bomb/footprint.rs)， 只实现当前对象已核实使用的距离和随机模板路径，未宣称覆盖其它构造参数。
2. 66A2C2…66A403 构造 CNDrawTail，虚表 DBA250。按 114F90C 选择 20、30、40 个动画实例，间距 9。前段长度为总数乘 D2AE74 后截断，选 Laser1，其余按 2 到 6 插值并限制到 5。669190 在普通绘制遍先调用 4A8550，只有状态 2 才进入 63C860 → 87E660、87EDC0、87E210。屏幕上重复绘制同一位置不增长轨迹。爆炸时 66C121…66C225 使槽 1、2 分别随机缩放和偏移，66C230…66C319 给槽 3、4 同一次抽取的角度和倍率，层为 −2 和 −1。两类轨迹共用 [ActorView](../../crates/client/src/actor_view.rs) 的绘制回调，入口见 [laser.rs](../../crates/game/src/passive_object/at_mechanic/laser.rs)。
3. 66C7EA、66C0A4、66C376、669C64 先将 +198 与地图 +114 的 +48 比较。出场 66C828、66C851 提交白闪 280 毫秒、Alpha 150 和放大 1.1 倍、过渡 50 毫秒。激光成对发射 66C0D4 及激光爆炸 66C3C7 均为白闪 80 毫秒、Alpha 40。三次 600F60 的第二参数均为 0，600FC9…600FCE 跳到 601004，不检查 600FD0…601002 的投影边界。601090 设效果 2、层 6。PlayerEffects::flash_screen 根据调用实参保留投影条件，ActorView 通过 visible_flashes 将两路交给同一时钟和混色器。换房时一并清理。激光爆炸 66C3A7 和导弹爆炸 669C95 另向 548E20 提交 (15,100)、(3,50)。[本机视角](../../crates/game/src/passive_object/at_mechanic_feedback.rs) 复用 FlashScreen、CameraShake 和 PlayerEffects::zoom，排除接收席及 AI 控制的 APC，不通过伤害包转发屏幕效果。

## 重建与检查

`.venv/bin/python tools/at_mechanic_resources.py` 逐项核对原版与工作区脚本。图集由项目 NPK 维护脚本按条目重新组合，声音从原 audio.xml 解析实际根组和样本。已挂载的公共素材不重复抽取。共用打包入口先处理 gunner-mechanic，at_mechanic 再按已挂载的清单去重。GUNHAWK_GUN、SPARROW_CREATE、EXTRUDER_READY 分别由漫游、机械、枪炮的共用声音包提供。图包清单 `dnf-client/at_mechanic-resources.json` 保存脚本 SHA-256、原包候选和每一项正文摘要。声音清单 `dnf-client/at_mechanic-audio.json` 记录原声库摘要、根组、子组和实际样本。

| 取值指令 | 原始语音或效果组 |
| --- | --- |
| 711457、71149F、7114D9 | R_FG_CDOWN、FG_VIPER、FG_GFORCE。audio.xml 将第一个组展开到 FG_CDOWN_01 与 FG_CDOWN_02 |
| 7179B3、71A043 | FG_KAMO、FG_ROBOTICS |
| 708643、708659 | FG_AIMBOMB、FG_ROBOTFIRE |
| 7188AB、7188B6、718A19、718AF9 | FG_G1、FG_G1_1、FG_G2、FG_G3 |
| 718BD7、6FE16D | FG_SPARROW_FACTORY、FG_G0_CHANGE |
| 668B3B、668EC0、66B1F1、66BBD8 | G0_GUN_LOOP、EXTRUDER_READY、G0_MISSILE、G0_LASER |

FG_G0 和其余效果取自对应 ANI、ATK 的声音字段。每个解析到 FILE 的标签均核对全部已安装声音清单，只允许一个正文来源。以下数量及摘要为当前安装。FG_G1、FG_G1_1、FG_G2、FG_G3 同时出现在两组的根标签，先生成的一组持有实际样本。若两组从空目录按发布顺序生成，这四份 WAV 由 gunner-mechanic 持有。

| 增量包 | 正文 | SHA-256 |
| --- | --- | --- |
| ImagePacks2/at_mechanic.npk | 35 个 IMG | `45c05d7b780a072dd84191ce461526fa42cb85c1d53bf19df2e6cf686fd6bf22` |
| SoundPacks/at_mechanic_sounds_char_gunner_f.npk | 15 个 WAV | `98e6a054626265210bc7b633c285e680d0ec68c806626a32a93ff47a39ca57a8` |
| SoundPacks/at_mechanic_sounds_char_gunner_f_effect.npk | 7 个 WAV | `e9b5afc82f95028bd82ccee99dadbdfe908b235809729816b5fa2023b619af68` |

- `.venv/bin/python tools/at_mechanic_resources.py --check` 在临时目录重建，逐字节核对 133 份脚本、35 个增量 IMG 和 27 个声音根组。
- `.venv/bin/python tools/at_mechanic_resources.py --check-pair` 在临时目录按发布入口顺序生成两套增量清单，核对脚本、音频依赖、图包及所有实际挂载正文。已安装的其它职业与基础素材只读。本次两组增量包共 76 IMG、65 WAV，逐项 SHA-256 一致且无重复挂载。男机械共用清单在 `missing_roots` 保留原缺项 POWER_UP，本次女机械 27 个声音根均能展开，未另造缺失声音。
- `.venv/bin/python tests/test_at_mechanic_resources.py -v` 核对原始和工作区脚本、三包全部正文、IMG 逐帧解码、Rust 与 Python 的独立 NPK 扫描及原 x86 调用参数。隔离执行保留原循环与分支，替换外部虚接口与显示设备，不连接实际进程。九项通过。66A2C2…66A409 另隔离执行低中高三档，保留原分支、BC7400 插值和截断，三档分别登记 20、30、40 条间距 9 的记录。核对 66B68E…66B6A1 构造和 87F570 的实际分支时，以距离 34、35、36、70 分别输入，前两者跳到 87F924，后两者到 87F601。以屏外投影执行 600FC9 时，位置门开关分别走 60107B、601004。NPK 维护脚本的十项自测通过。
- Rust 测试名为 `at_mechanic_body_and_shells`、`at_mechanic_laser_trail_and_explosion`、`at_mechanic_footprint_distance`、`at_mechanic_feedback_local`、`at_mechanic_audio` 和 `at_mechanic_g0_wide_render`。回放设 `DNF_AT_MECHANIC_FRAMES` 指向空目录以保存关键阶段和测量记录，使用桌面 854×480 及手机 2868×1320 投影到 1043×480。手机安全区宽高的依据见[移动端视口](../resources/mobile-viewport.md)。未实测手机、跨设备联机、原客户端逐帧对照或实际扬声器。视觉随机数使用项目的模拟时钟，未逐帧复原原客户进程的全局随机调用顺序。

### 宽屏回放

运行 `.venv/bin/python tools/at_mechanic_replay.py` 经过正式技能栏与技能环，或指定 `--binary` 复用已编译的 dnf-client 单测程序。仅复核已有记录可用 `--verify-only --frames 目录`。约定每个方向和宽度各一份 JSON，每帧的 `counts` 依次为被动物件数、附层数、粒子数、发射器数、独立世界动画数，`layers` 依次为导弹烟迹、激光爆炸、激光尾迹、机枪弹壳、退场动画的可见控件数。对每组控件只隐藏该组后再渲染，`pixels` 保存首次改变像素的毫秒与像素数。计时只含战斗更新、场景提交与第一次增量绘制，排除整帧复核、局部裁剪、隐藏比较和 PNG 编码。

本轮使用 `artifacts/at_mechanic/isolated` 的 12:23 快照构建 `artifacts/at_mechanic/client-replay`，SHA-256 为 `4749628a89e50e5ee7523dc194474dc126784bdd59a29362047b359c88745aef`。在洛兰无目标场景以 60 级成长类型 0x13、79/80/81/95/96 分别为 5/5/7/1/1 级、装备 31337 和 3037×5 启动。桌面用已绑定的两枚快捷键。手机用 2868×1320 窗口和 2496×1260 安全区内触点，经 Canvas::pointer 换算后由同一个技能环向上、向右依次滑出。首轮加载资源耗时和其它进程的调度等待均包含在墙钟计时内，未运行发布版或真机图形后端。

检查每个关键帧的整帧与增量重绘像素完全相等。在母机到场、白闪、激光爆炸和退场另检查局部重绘。以 20 毫秒步进，出现新阶段时保存画面，导弹、激光及退场期间每 160 毫秒另取一次样。此处的时刻从回放开始计算，和技能自身的状态时钟分开。

四轮各更新 1008 次、保存 56 帧。每轮均经过 11 个阶段并于 20140 毫秒清场，32 个采样时刻同时有至少 4 个物件和粒子。每轮峰值为 13 个 OBJ、39 个附层、23 个粒子、2 个发射器与 2 个独立世界动画。采样帧中各组可见控件的峰值为烟迹 26、激光爆炸 25、激光尾迹 221、弹壳 13、退场 1。下表为首次产生像素差的时刻及差异像素数。

| 画布及朝向 | 烟迹 12640 ms | 爆炸 17840 ms | 尾迹 16800 ms | 弹壳 12640 ms | 退场 18840 ms |
| --- | --- | --- | --- | --- | --- |
| 854×480 右 | 939 | 34086 | 15424 | 392 | 8727 |
| 854×480 左 | 938 | 32705 | 15549 | 392 | 8821 |
| 1043×480 右 | 939 | 34075 | 15420 | 392 | 8727 |
| 1043×480 左 | 938 | 32723 | 15562 | 392 | 8821 |

| 画布及朝向 | 更新均值 ms | 绘制均值 ms | 绘制中位数 ms | 绘制 P95 ms | 最慢绘制 ms | 对应时刻 ms |
| --- | --- | --- | --- | --- | --- | --- |
| 854×480 右 | 1.826 | 288.455 | 235.085 | 685.251 | 1645.784 | 920 |
| 854×480 左 | 1.115 | 168.739 | 156.583 | 359.451 | 490.792 | 15360 |
| 1043×480 右 | 1.592 | 228.158 | 215.013 | 514.325 | 788.193 | 19840 |
| 1043×480 左 | 0.958 | 236.083 | 231.108 | 558.288 | 687.961 | 17840 |

本次未优化的软件绘制耗时较高，最慢帧发生在首次绘制 G-1。取样集中在弹体存续期间，不能换算成正常游玩的平均帧率。先前的回放在切换手机左向时遇到弹药资源清单变更而终止。复用相同程序从头重跑后四组均通过，先前完整保存的三组 168 张 PNG 与此轮逐字节一致。原始记录在 `artifacts/at_mechanic_resources/retry.log` 和 `frames-retry/`。[逐帧记录](evidence/at_mechanic_replay.tsv) 保存 224 张 PNG 的摘要，整表 SHA-256 为 `a948c1e33ea5764a7b7f4222c5b29b0ede6fd88e1e9c27bb51bcc0f81fcda86c`。空白像素列表示当帧未记录该组的首次像素差。

```sh
frames=$(mktemp -d)
.venv/bin/python tools/at_mechanic_replay.py --binary artifacts/at_mechanic/client-replay --frames "$frames"
.venv/bin/python tools/at_mechanic_replay.py --verify-only --frames "$frames" --evidence "$frames/replay.tsv"
cmp "$frames/replay.tsv" docs/pvf-script/evidence/at_mechanic_replay.tsv
```

### 单人和两人同帧的对象与轨迹回调

[at_mechanic_render.rs](../../crates/game/tests/at_mechanic_render_test.rs) 加载真实角色和 PVF，各自按快捷键 79、96，用 20 毫秒步进至物件、粒子、发射器与轨迹全部回收。两名机械师分别从 [0x111, 11] 与 [0x111, 12] 持有对象，朝向相反，同一时刻分别执行角色、物件、粒子更新，再调用两条轨迹的真实绘制回调。都在无锁定目标的分支。每一方都检查 1 架 22269、24 枚 22271、12 枚 22272 的不同本地实例。两人数据按当帧相加后再取峰值。不同列可发生在不同帧。本项不含最终画布光栅化、战斗碰撞、跨席封包和物理设备。

| 人数 | OBJ | 附层 | 粒子 | 发射器 | 独立图形 | 烟迹提交 | 激光尾迹提交 | 清零毫秒 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 13 | 39 | 25 | 2 | 2 | 55 | 260 | 20140 |
| 2 | 26 | 78 | 50 | 4 | 4 | 109 | 517 | 20140 |

| 人数 | 更新均值 ms | 轨迹及统计均值 ms | 合计均值 ms | 合计中位数 ms | 合计 P95 ms | 合计最慢 ms |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 2.686 | 0.179 | 2.865 | 0.123 | 18.645 | 111.146 |
| 2 | 5.653 | 0.485 | 6.138 | 0.347 | 34.101 | 130.286 |

Darwin arm64，Rust 1.100.1，未优化测试库，各 1008 帧。每帧用 Instant 量取，P95 为升序第 ceil(0.95×1008) 个观测值。并行构建期间有长尾，数据包括调度等待，不据此推断发布版本帧率。粒子的抽样和轨迹会受每次运行的时间序列影响。已编译 dnf-game 库的 SHA-256 为 `e4def358e77558faa4b3c9c322e0e92a0c3299322e4496dace502558a5be5d3d`，单测程序为 `5f063d977b5da4d0cea6e86365ed43de0d48a4374e5603bb23ef9576d8ac688d`。本轮原始记录在 `artifacts/at_mechanic_resources/stats/`，96-1.csv 和 96-2.csv 的摘要分别为 `bf65bf7d5345fbbe944ef4a4d9987699941d738d0bfa6104c4ff9d9099df6e90` 和 `06693997f23e76004b23a1d6e0c617a562956a280272d57fad6317f8366f138d`。复测使用新目录保存每帧数据。

```sh
stats=$(mktemp -d)
DNF_AT_MECHANIC_STATS="$stats" RUST_MIN_STACK=16777216 cargo test --locked --offline -p dnf-game --test at_mechanic_render -- --nocapture --test-threads=1
.venv/bin/python tools/at_mechanic_replay.py --stats-only "$stats"
```

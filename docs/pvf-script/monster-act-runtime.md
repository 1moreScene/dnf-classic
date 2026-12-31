# 怪物 ACT 执行与资源校验

依据本机 Citris60 1.1.0。脚本采用归档根相对路径，动作与帧从零计。本文的地址是同一映像的十六进制虚拟地址。

- Script.pvf 50325，SHA-256 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。
- raw-exe/DNF.exe，映像基址 `400000`，SHA-256 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。

## 声明、装载和执行

`511958…5119D8`、`512A00` 按原下标建立攻击动作。保留有主体的演出槽，缺失的主体不挤占后续下标。是否初始开启、冷却与实际选招分别读取 MOB 和 AI。独立的 ATK 可以缺省。ACT 由触发器选择行为，装载器从行为声明绑定 OBJ、PTL 和换用的 ATK。单独的震屏、闪屏、换招、特殊附加都可执行。动作的执行与资源清单、文件路径名单无关。

`7C22C0` 产生的派生类仍有自己的虚函数，例如 `800373` 的五向发射和 `7E91F7` 起的四次发射。没有同槽投掷声明时保留有指令依据的创建入口。派生投射物的发包和收包共用实际装载的原槽。预警、地雷、瞄准炸弹、魔镜按创建者、物件类型、实例号和相应参数校验。普通地面动作仅有演出命令时不能借 04h 改变高度。原生入口见[怪物攻击证据](monster-attacks.md)。

## P1 战斗结果

- **触发器和冷却。** MAP 7103 合体生成的 56409 在 Scream.act 第 3 帧提交队伍眩晕并禁用自身触发器。后续 AI 查询、切回同一原槽都读取实例的开关。保留原槽 90000 毫秒冷却和直接异常请求，不额外增加无敌帧判断。详见[诺伊佩拉](noirpera.md)。
- **处理动作。** `512C75` 绑定独立处理动作，`4A8B33…4A8B6C` 分别取 +11C 和 +128。`AE7864` 空主体不推进动画，`AE5320`、`AE5820` 仍派发事件。处理动作跨普通换招保留。受击记录当次攻击者，注销记录退出对象及最后坐标。MAP 6803 的 56116 受击创建 8645，56117 在对象注销位置创建 8635 并恢复自身 10% HP。MAP 9304 的 56710 按 LAST ATTACKER 检查高度 130。没有主动画的处理动作不会因安装而产生一次虚构的 Tick 或 ON SET ACTION。无 ON、无帧条件的组由 AE5320 与 AE5B70 在实际受击或注销时检查，见[悲鸣洞穴](screaming-cave.md)。
- **创建和收包。** `AF5050`、`AEB972`、`4FB5F0` 读取创建指令、选择行为并创建物件。控制席先发送 33h，处理动作的种类与下标为 13、0。普通与处理动作共用 15h 发布和登记。接收席按原声明、受体和网络身份核对，拒绝错参和重复登记。控制权交接时清除仅用于核对的待收创建。
- **恢复和异常。** 自身及其他受体共用 HP、MP 和异常入口。角色、APC 与怪物由受体控制席请求并同步。MAP 6805 的 61147 恢复自身 100% HP，6806 的 61143 进食恢复 10%，9107 的 56703 治疗自己和队友。`AEEBC3…AEECA8` 将加速等级原样传给 +424，`4BA9DC` 拒绝零等级。56703 与 61111 的加速声明均填零，测试区分请求到达和状态实际建立。
- **同帧多行为。** `AF5B95…AF5C6E`、`AEC4BF…AEC562` 切换攻击资料。`AF6669…AF670F`、`AED23E…AED26B` 调用 `43E6F0` 清空命中或 `43E480` 改变开关。预读只展开无条件、目标为自身的帧，运行时按实际选中行为的顺序保存各帧状态。56116 原槽 0、2 第 4 帧切换 Attack2.atk 并重置，伤害加成、浮空和推开为 −10、200、500。56709 原槽 6 在第 0、8、16、24 帧重置。停在一帧不会重复重置，换招恢复原槽。

## P2 AI 和动作指令

- **目的地。** `7ACA5C → 546140 → 545770 → 539FA0` 经 `5427F0` 初始化变量。攻击事件在 `54631D…54632F` 检查是否命中，并在成功时写变量 16 为 1。新一轮目的地求值读到未写入时的 −1。MAP 13026 的 61100 对相隔 700 的目标选出模式 2。
- **伪装。** `AF0E87…AF0E95` 调用 +524 的 `4C2F00`。MAP 9307 的 56452 原槽 5 第 4 帧执行 CAMOUFLAGE 1 9000。伪装跨动作计时，影响选敌、透明度和进入、解除动画，保留实体受击框。
- **队伍目标。** `AF90C3` 读取命令 48h，`AF1169…AF13B0` 选择席位，`544CE0` 提交目标。单人取实际席位，多人先取指定席位，缺席且第二项为 1 时才从当前目标下一席环绕。61137 至 61139 为声明样例，未据此添加地图摆放。播放入口在缺少末项时按 `899580` 返回零，严格入口保留诊断。
- **类别和随机编号。** `AF7065 → 899580` 要求整数，遇到下一标签时保留游标并返回零。紧接 FIXTURE 的 16 份脚本不自动改成类别 24。`AF506A → AF3E80` 识别 RANDOM，`AF4189…AF41B1` 仅在静态枚举时包含两端。实际创建的 `AEB760 → AE34A0` 对两端距离取余，排除较大端点。junk_thrower 和 bomb_thrower 的 shoot.act 可抽取 8000 到 8004。该范围不影响其他 ACT 的固定 8005。见 [绿都格罗兹尼](fortress-grozni.md)。

### 青苹果萨蒂的冰光环

MAP 9106，56702 原槽 4，`monster/newmonsters/bantu/sati/action/magic.act` 第 9 帧选择自身。另两份声明同样选择自身，`monster/act8/masaccio/action/stayb1.act` 在 ON SET ACTION 传入 80、150、4000，`monster/goblin/action_goblin/iceappendage.act` 在第 2 帧传入 100、300、10000。这里只对萨蒂做了受体计时回放。

1. `AF82E6` 读取命令 23h，三个整数为攻击力 100、半径 300、间隔 10000 毫秒。`AEFEBA…AEFF85` 按半径、间隔、攻击力传给 `5EA110`。CNAuraMasterIce 的构造链为 `5E43C0 → 5E4340 → 5E41C0`。主动画经 `5E7850 → 577D70` 取 `Common/Etc/Animation/Aura/IceAuraMaster.ani`，按施术者位置绘制。
2. 第二虚表 `D4C574` 的 `5E7870 → 4FB700` 判断敌我。每 500 毫秒检查范围，`5E88A0 → 5E7FF0` 按来源和受体建立 CNIceDamageFromIceAura，`5E8919` 播放 AURA_ICE_SET。`5E7F00` 离开范围时解除该来源的附加。重入重新计时，来源死亡或注销后清理。
3. `5E7FF0` 的 +80 存攻击力，+8C 存间隔，+64 初值为半个间隔。`5E9AF0` 装载 `Common/Etc/Particle/Aura/` 下的 IceAuraMinionSnowFlake.ptl、IceAuraMinionSteam.ptl。`5E8930 → 577CF0 → 578EA0` 先检查经过时间严格大于当前间隔，首击后改用完整间隔。随后高度超过 50 时重置时间并暂停发射，否则由 `520160` 在受体坐标发射。已生成的粒子独立结束。
4. `578F2C → 5E7CF0 → 5E7AC0` 经 `4A8E70` 检查受体控制权。`5E7C2B → 6BE920` 保持受击反应并取受体半高，`5E7C65 → 4FA3A0` 创建 42003，`5E7C78` 播放 AURA_ICE_DMG。+434 检查未冰冻时经 `938730` 查状态 1 的等级 7 时长，再经 +424 以概率 25、等级 10 请求冰冻。两次等级参数用途不同。
5. 项目复用即时攻击的 15h、13h、14h 和异常的 0Eh。接收端核对来源、受体归属、攻击力和当前光环登记。测试在施术者与受体控制席不同的场景检查计时、42003 的实际攻击力以及拒绝伪造参数。没有进行真实双机抓包、原版逐帧对照或冰冻概率统计。

## 61 份 ACT 播放诊断

[逐份记录](evidence/act-playback.tsv)按首条错误分类，目录中有 58 份怪物 ACT 和 3 份被动物件 ACT。表中的 MOB 栏只计 monster.lst 登记文件直接声明的槽，空栏不排除经换招、OBJ 或原生调用间接使用。运行时不读取这两份证据表。

| 首条诊断 | 文件数 | 同版处理 |
| --- | ---: | --- |
| 公共读取器遗漏 | 31 | 25 份转向、4 份累计伤害窗口、2 份状态 3。另有一份索引终止符异常的动作也使用转向。AF8831、AF8894 与 AF106A、AF107D 共用行为读取，简单自身触发器投影到帧事件。带 HP 或对象条件的朝向由完整触发器执行。 |
| 原脚本异常写法 | 26 | 见下表。严格检查保留这些错误，播放按原组边界执行。 |
| 原版读取后未提交 | 2 | AFA1B2…AFA206 读 CHARACTER COOLTIME RESET 的一个整数，AFAE89…AFAF09 读 CHECK AREA 的四个整数。二者均跳过 AFCF20，不重置冷却、不添加区域条件。 |
| 缺少执行机制 | 2 | SET RANDOM TARGET 与 CURSE APPENDAGE。 |

| 原脚本 | 份数 | 读取边界 |
| --- | ---: | --- |
| CHANGE ACTION FILE 的 MOVEBACK、SET ACTION 的 PATTERN、TRIGGER 的 OFf | 5、2、3 | AF9ABA、AF6D1D、AF620B 分别走到 AFA500，保留已提交的前缀，跳过余下组内指令。开关区分大小写。 |
| GET TARGET 的 LAST ATTACKSUCCESS | 4 | AFB888…AFBA50 仍提交 22h。B00086 拒绝空集合，B00284 对无效排序字段不重排、不截取。 |
| IS INDEX 误写结束标记、SET SPEED 重复列表起始标记 | 4、4 | AFB291 → 89B170 消耗首个非整数。AF3F64…AF3FDA 读取整数候选后回到 AF5FFD 扫描其余轴。 |
| 只有行为号的 DO BEHAVIOR | 2 | AFC153 → AFC3A3 未获得选择器，不补 ME。 |
| APPENDAGE、SET ACTION ATTACK 多余数字 | 1、1 | AF7BE1、AF6CF1 只读一个标量。89ADB0 向下定位标签。炎猫妖 61116 的攻击号为 1。 |

波西克 56714、61712 的 grap.act 行为 7 为 SET ACTION DAMAGE NOW。AF6A7E 提交 12h、3、11。AED5EC、AED9A8 向 +2A0 请求状态 3，但没有传受击参数。4CA481 直接读取前三个数。两份脚本没有触发器选择该组，现保留指令与原组号，不伪造方向、硬直或受击动作下标。尚未确认外部强制调用这个空参数状态的结果。

比特·伯斯提 56506 的 changetarget.act 在 ON SET ACTION 选择 ME。AF9078 提交 45h，AF13BA…AF1451 按本次受体数取余，来源要求 CNAIMonster，目标要求 IRDCollisionObject。544CE0 写 +2D0，已有 +308 优先。项目沿用怪物目标变更和同步入口。该原档只有一个自身候选，多目标时未做原机随机序列对照。

## 诅咒光环与怨恨之摩根

1. 哥布林样例 curseappendage.act 的第 2 帧选择自身。AF8514…AF85BC 提交 24h，参数为 100、300、10000、50000。AF04B3…AF0590 调用 5EA150，+50 安装，7E5350 写 +B8。5E8270 把伤害存入 +80，第三个 ACT 参数存入 +84，+B8 进入受体 +8C 计时器。未发现 5E9C60 以 +84 取代等待时间。
2. MAP 4235 行 5、4236 行 6 的 402 由 7C3662 → 7E8BA0 构造 CNGhoulMorgan，虚表 E67DC4。7E8510 收到零，7E85E5 设置本地状态 17，7E862E 取 MOB 的 etc motion 0。7E60D0 → 7E5600 → 7E64C0 将主体保持在第零帧，朝右。4FC970 的范围是横纵各 200，包含边界，排除伪装和非敌方。双方本地重启动画，7E5550、7E58E0 将附加动作 1、2、3 挂到 −100、100、200 层，播放 BORROW_UP。主体结束后 7E5930 卸下三层，回到站立。7E8A50 → 4F7670 → +43C 安装 GhoulThrowerClothes.equ，起身服装层与站立服装分开。
3. +238 的 7E7300 检查 +3008 和 +3024。首次起身结束后，7E7351…7E73D0 从 ghoulmorgan.mob 的 int data 取半径 400、保留参数 100、伤害 300、等待 8000，经同一个 5EA150 安装。换招不重置光环。该路径不引用哥布林样例。
4. 5EA16E → 5E43C0 → 577F10 指定标志 12h 与 100 毫秒扫描。578320 排除自身，5E78D0 选择角色和同队怪物。5E8A50 以 125 毫秒更新主体粒子，5E8AD6 和 5E8C94 将高度加 32。5E9C17 取 Common/Etc/Particle/Aura/CurseAura.ptl，5E9CFB 取 Monster/Ghoul/Particle/GhoulCurse.ptl。两份 ANI 相对各自的 PTL 装载。
5. 5E9070 → 5E8270 为角色创建 CNDarkDamageFromCurseAura。5E9C60 等待到期后发出预警，再等 1500 毫秒，下一次推进检查受体控制权 4A8E70、高度严格小于 50 和 +308 受击门。6BE920 取半高，4FA3A0 请求 42005 并保留受击反应。沿用 15h、13h、14h 的即时攻击处理。接收端核对来源、受体、对象、伤害和控制席。5E8080 退出范围解除附加。此处受击门与融合僵尸的直接异常请求彼此独立。
6. 5E91D6…5E92E0 同队怪物由来源控制端恢复最大 HP 的 1%，477160 安装能力 10、操作 1、值 300、期限 5000 毫秒的 ChangeStatus。5E8256 退出时解除。离线测试覆盖两处原图、伪装、边界、起身附层与换装、预警和受击门。客户端离屏测试对比摩根站立服装在左右朝向的可见像素。没有真人跨机抓包或原版逐帧画面对照。

主光环与预警分别复用 active-status 的 curse.img 和 dungeon-breakable 的 ghoulcurse.img。起身主体和装备层在 dungeon-monster-objects 包，两层碎石在 dungeon-sealed 包。普通服装的 ghoulequipment.img 由 monster_equipment.py 从原包选取重封。资源脚本检查摘要和包内条目，游戏侧直接解析 PVF 的路径与参数。

## 全登记表的 36 个缺失路径

[49 处原声明和行号](evidence/monster-missing-references.tsv)由 tools/audit_monster_references.py 独立生成。从早期 25 个缺失路径的地图范围扩展到完整登记表，以本机原档核对 14907 份脚本，按声明文件目录规范化，另查根路径。LShoot1.atk、WaveAttack.ptl、Priest2_Angry.ani、JeffBazookaSmoke_fornt.ani、SweepingLegOfLotus.ptl 在全归档都没有同名文件。另 31 个路径只在其他目录有同名项，包括八份蛇的附层和六份 roket 粒子动画。没有同版路径重定向证据，未用文件名推测替换，也未删除槽位。此统计包含可选槽、重复引用和 OBJ 的字符串参数，不能直接按实战装载失败次数解释。

另有[未登记编号及原包缺图](evidence/monster-missing-assets.tsv)。monster.lst 缺 61406、61460、61461。passiveobject.lst 缺 8029、8870、8871、8872、8883、8885、8887。全量原 NPK 未找到 engineer_light.img、silverman.img 的声明路径。对找得到的 1332 份图集，去除其他包已有项后重打 747 份。用 test_monster_dispatch 独立核对登记覆盖、来源、缺口和装包集合。

## 重建和验证

按顺序在仓库根目录执行。NPK 和安装清单为本地生成物，素材只取本机原包。

```sh
.venv/bin/python tools/monster_equipment.py --generate
.venv/bin/python tools/active_status_resources.py --appendage --refresh-manifests
.venv/bin/python tools/monster_act_objects.py
.venv/bin/python tools/dungeon_entry_resources.py
.venv/bin/python tools/dungeon_entry_resources.py --check
.venv/bin/python tools/verify_client_resources.py
.venv/bin/python tests/test_monster_equipment.py
.venv/bin/python tests/test_act_diagnostics.py
.venv/bin/python tests/test_monster_audit.py
```

[行为回归](../../crates/game/src/dungeon/battle/peer/tests/act_runtime_test.rs)使用真实摆放、指定动作和事件。离线回放覆盖 974 张地图、323 种摆放样本和 1115 个已装载攻击槽。资源校验另含特殊首房，共 984 张地图。[通用 ACT 统计](ai-act.md)独立检查所有目录。装房、编译与逐帧战斗验证各自覆盖不同范围。

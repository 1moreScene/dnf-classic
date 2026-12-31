# 第十一阶段　施法拒收、职业安装与角色退出

[第十阶段后复审第 1.2 节和第 4.1 节前两行](../../artifacts/skill-architecture/review-after-phase10/README.md)指出，枪手和圣职者可能在拒收下一次施法前撤掉上一段的准星或引导。两例都在进程内直接提交角色状态请求时复现。**拒收施法时保留原状态是项目规则。** 原版指令能核对正常阶段写入、出手和中断条件，尚未证明原客户端收到残缺或重复请求时如何处理，也未证明自然输入或双端联机会产生这两种序列。

## 原版依据

本地 Citris-60 `raw-exe/DNF.exe` 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。在仓库根运行 `.venv/bin/python -B tests/skill_architecture/phase11/casting.py`。该[脚本](../../tests/skill_architecture/phase11/casting.py)通过 OriginalPhysics 校验文件和映像地址，读取状态跳表并反汇编下列指令。此项为静态核对，未启动原版客户端。

|原映像虚拟地址|能核实的内容|
|---|---|
|`4E8AED…4E8B3B`|公共入口写入 `+2CF0` 阶段。阶段非零跳转至 `4E8DD1`。首段再写 `+2CF8` 物品类型和 `+2CFC` 编号，续段沿用已有编号。|
|`70C423…70C453`、`70C5CA…70C5DB`、`7191D4`|卫星射线 54 在 `70C441` 按旧阶段撤层。下一状态仍为 10 时跳过此处的准星清理。其余状态在准备阶段经 `4E47E0` 清理，正常出手经 `4E48A0` 取点。|
|`774D12…774D23`、`775568…775588`|圣职者先调用 `4D16D0`。跳表 `77952C` 的状态 10 入口先查物品类型，再读技能号并取得技能。|
|`75CBA1…75CC03`、`76AD3F…76AD98`|正义审判 81 已出手后开启 `+2330` 的跳跃许可。引导检查跳跃输入、`+3804` 物件的状态 4 或 5。物件缺失时才比较状态计时与 1000 毫秒。|

## 项目中的状态处理

[普通装载](../../crates/game/src/jobs/player/load.rs)用同一个职业号选择角色、职业技能表、技能环境及修正链。[APC 初装](../../crates/game/src/dungeon/battle/apc.rs)和[换装](../../crates/game/src/dungeon/battle/apc/items.rs)沿用该角色的 `install_skills_with_equipment`。[技能安装](../../crates/game/src/jobs/player/skill_install.rs)先核对职业枚举、`getJob` 和修正链是否一致，再按职业选择需要的实例。未发现这些入口允许切换成另一个职业的技能表。圣职者的安装只由本职业分派，接收他人增益的资格仍在受体处理。

1. [状态入口](../../crates/game/src/jobs/player/state.rs)在旧状态可读时调用 `prepare_entry`。远端状态 10 先做同一次检查，再进行地形预判。普通增益和受身蹲伏沿用 `Profession::buff_caster`，物品投掷和放置按物品类型分流。
2. [公共施法](../../crates/game/src/character/casting.rs)识别普通技能的准备、选人和出手，检查前一阶段、计时、速度和本段主体动作。职业决定能否接受由物件或收尾动作控制结束的 `-1` 时长。选人只重置本段时钟。技能号与个人受体随本次准备结果传入提交，不跨帧缓存第二份请求。
3. [枪手](../../crates/game/src/jobs/gunner/common/casting/mod.rs)核对装载实例与各技能的参数，弹药支援使用已有席位。[圣职者](../../crates/game/src/jobs/priest/common/cast/mod.rs)区分自身、队员和接收时已离队的受体。不同技能保留原先对控制席距离、成员缺失、学习等级及有效资源的要求。[格斗家](../../crates/game/src/jobs/fighter/callbacks.rs)先检查抓轰炮来源、念气波蓄力和念气增益目标。[鬼剑士](../../crates/game/src/jobs/swordman/techniques/casting.rs)先检查技能归属、姿态和波动刻印等条件。[魔法师](../../crates/game/src/jobs/mage/common/caster/casting.rs)自己处理连续准备、移动施法、空中参数与蓄力，继续允许相应的观察席初始技能。
4. `commit_entry` 在检查成功后保存命中停顿，按原时点处理职业退出、公共状态结束、动作安装和停顿恢复。卫星射线出手取点、弹药中断冷却及战术镜头回移由枪手处理，正义审判引导由圣职者处理，待发念气波由格斗家处理。魔法师和圣职者仍区分换段与替换。选人、连续落雷和移动施法各走原有续段条件。

上述保护覆盖施法请求在预检阶段被拒收的情况。技能提交后才执行的物件创建、动画实例启动、场景资源故障，以及其他状态的执行错误不在此次保证范围内。

## 回归项目

|测试入口|核对结果的方式|
|---|---|
|[gunner_launcher_satellite_rejected_preparation_keeps_cursor](../../crates/game/src/jobs/gunner/launcher/satellite/satellite_test.rs)|左右上方各移动准星 100 毫秒。拒收短参数、错误准备时间、错误选点和带目标出手后，核对准备阶段、附层和准星。正常出手只生成一根光柱，落点等于原准星。|
|[crusader_judgement_rejected_release_keeps_channel](../../crates/game/src/jobs/priest/crusader/attacks/attacks_test.rs)|状态 2 和 3 分别插入重复出手，核对拒收原因、附层、计时以及随后 500 毫秒的引导和物件身份。最后正常打断。|
|[casting_profession_installation](../../crates/game/src/jobs/player/casting_test.rs)|同号 81 在男女枪手和圣职者间交叉提交。分别检查职业环境不一致、修正链不一致、实例缺失、零级及重新安装。|
|[casting_ammo_rejected_target_keeps_selection](../../crates/game/src/jobs/gunner/common/ammo/ammo_test.rs)|选人期间拒收无效席位和重复选人，随后仍能向原队员交付弹药。|
|[casting_fighter_rejected_charge_keeps_pause](../../crates/game/src/jobs/fighter/common/projectiles/character/character_test.rs)|本地和观察席拒收非法蓄力、速度或阶段时保留命中停顿、附层和计时，再正常出手。|
|[casting_swordman_rejected_preparation_keeps_mark](../../crates/game/src/jobs/swordman/asura/asura_runtime_test.rs)|同帧多次错误请求保留波动刻印准备和冷却，真正离开时才启动中断冷却。|

另保留[公共增益、受身蹲伏、物品投掷和法师拒收](../../crates/game/src/jobs/mage/casting_test.rs)、[移动施法](../../crates/game/src/jobs/mage/elementalist/elementalist_test.rs)、[合法替换](../../crates/game/src/jobs/mage/elementalist/awakening/awakening_test.rs)及[雷龙退出](../../crates/game/src/jobs/fighter/common/projectiles/character/tests/nen_test.rs)的既有用例。[第四阶段调用检查](../../tests/skill_architecture/phase4.py)逐段核对角色预检、命中停顿、职业退出和提交的唯一调用及顺序。Rust 测试的实际运行范围以本阶段统一验证记录为准。

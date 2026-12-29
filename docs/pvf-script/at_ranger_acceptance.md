# 女神枪手漫游枪手与沾血蔷薇的验收记录

## 角色和学习入口

[同版原表](evidence/at_ranger.json)按职业 5 的 LST 逐个读取，保留普通转职 1 或第二表下标 2 有上限的 65 条记录。此集合还含全职业通用、生产和公会技能。实际转职和觉醒另查适用职业、角色等级、SP、导师、前置技能和任务，[学习与动作证据](at_ranger.md)记录了调用地址及散列。测试 at_ranger_twin_learning 和 test_at_ranger.AtRanger.test_tables 分别检查学习入口和原包。94、100 都不能仅凭普通上限判断为不可用。

## 本批接入与共用回归

表内用例名可在 crates/game/src 搜索。共用项由男女枪共享，使用同一份命中、状态或技能实现，技能实例仍按职业装载。涉及队友的模拟用例在同一进程内使用独立的施放者与接收者。手机回放、临时频道和模拟收发的结果分列。

| 原技能 | 本次范围及入口 | 可复查测试与资料 |
| --- | --- | --- |
| 5 爆头一击 | 共用。5 与 20 的触发、24 取消、枪弹固定攻击与职业冷却 | at_ranger_shared_cancel，gunner_ranger_turning_shot，[射击](gunner-shot.md) |
| 9 枪舞 | 新增女枪实际分支及与男枪共用的 RandomShoot。起手、攻击、枪口、受体历史和回收 | at_ranger_dance_columns、input、weapons、peer、party，[枪舞](at_ranger_dance.md) |
| 10 远程格挡 | 共用。职业允许表和受击回调 | gunner_ranger_hawk_guard，[远程格挡](gunner-ranger-hawk.md) |
| 11 快速拔枪 | 共用。射击速度和 5、20 取消入口 | gunner_ranger_fast_shoot、at_ranger_shared_cancel，[共用分支](at_ranger_shared.md) |
| 15 移动射击 | 共用。发射时限、移动、弹数、方向与退出 | gunner_ranger_rapid_walk_peer、interrupt、pvp_shots，[移动射击](gunner-ranger-rapid.md) |
| 20 回头一击 | 共用。转身和弹种消费 | gunner_ranger_turning_shot、at_ranger_shared_cancel，[转身](gunner-ranger.md) |
| 22 左轮精通 | 共用。实装等级和武器切换 | at_ranger_shared_clock_swap、gunner_ranger_revolver_clocks，[左轮](at_ranger_shared.md) |
| 23 快速填装 | 共用。续发、装填、换回左轮 | at_ranger_shared_clock_swap，[装填](at_ranger_shared.md) |
| 24 强制 - 爆头一击 | 共用。已学和未学分别由 11 接 5、20 | at_ranger_shared_cancel，[取消链](at_ranger_shared.md) |
| 26 复仇反击 | 共用。反击按键、受击状态、冷却、打断 | gunner_ranger_hawk_counter、interrupt，[反击](gunner-ranger-hawk.md) |
| 32 三重控制 | 共用。上旋踢进入后续控制并触发 94 | noirpera_apc_triple_clutch、at_ranger_cut_followups，[近战](gunner-melee.md) |
| 35 音速劫击 | 新增女枪分支。AirRaid 读取本职业动作、窗口和攻击。验证控制席、队员、决斗场和打断 | at_ranger_sonic_columns、hit、peer、interrupt、pvp_exit，[音速劫击](at_ranger_sonic.md) |
| 51 双鹰回旋 | 共用并核实女枪投射坐标。spawn_skill_stationary_with → start_gunhawk 保留质量参数，按键接续 | at_ranger_sonic_hawk_offsets、at_ranger_hawk_party_hits、gunner_ranger_hawk_double、room，[双鹰](gunner-ranger-hawk.md) |
| 55 漫游枪手皮甲专精 | 共用。角色属性入口及穿脱装备 | test_at_ranger_shared 的 test_mastery_and_chain，[专精](at_ranger_shared.md) |
| 60 死亡左轮 | 共用。等级取值、换房、换枪、已发射子弹和暴击修正 | at_ranger_shared_buff_swap、gunner_ranger_death_by_revolver，[增益](at_ranger_shared.md) |
| 72 多重爆头 | 共用。武器条件、方向选择、批次、命中及接收 | gunner_ranger_rapid_multi_peer、support_order，[多重爆头](gunner-ranger-rapid.md) |
| 94 隐匿切割 | 新增。VeiledCut::enter、jump 与六种来源，22263…22268 保留原二级来源 | at_ranger_cut_shortcuts_and_exit、followups、interrupted、spriggan_jump、peer，[切割](at_ranger_cut.md) |
| 100 双枪极舞刃 | 新增。TwinGunblade、45…55、定点枪弹与两枚带 PTL 的刀刃。材耗、派生键、受击、吸附、退场、镜头 | at_ranger_twin 系列和 test_at_ranger.py，[参数与调用链](at_ranger.md) |

## 前置与通用技能

* 3 上旋踢、4 后撩踢、6 钉刺射、7 刺踢、8 起身上旋踢、14 BBQ、18 强制 - 刺踢、19 强制 - 钉刺射、25 强制 - BBQ、84 强制 - 后撩踢和 86 强制 - 上旋踢共用 [近战入口](gunner-melee.md)。[钉刺射](at-gunner-spriggan.md)区分试探命中、抓取后追射和后跳，94 只在证实的动作入口创建。5 种枪械的操作走 at_gunner_common_cancel_inputs_five_weapons、at_gunner_rising_windmill_inputs_five_weapons。受体释放及弹种回归走 at_gunner_spriggan_release、peer、silver_bowgun。
* 2 冰冻弹和 40 反坦克炮经 [装填](gunner-ammo.md)、[重火器](gunner-heavy.md)。42 危机追击者与 27 RX-78 追击者经 [机械](gunner-mechanic.md)。分别由 at_ranger_stolen_skills、at_ranger_ice_room_contact、at_ranger_steyr_monster、at_ranger_cross_crisis 和 at_ranger_crisis_summon 使用 job 5 的实例，和 job 2 的同名用途共用断言。判定偷学资格和实战可触发是两个独立入口。
* 12 M-137格林机枪、13 M-3喷火器、16 强制 - 格林机枪、30 银弹、33 空中射击、37 浮空铲、47 浮空弹、56 G-14手雷、85 强制 - 浮空弹沿用[女神枪手](at-gunner.md)和[通用技能](gunner.md)。本次重点交叉检查了发射、弹种、贯穿和取消，未将这些技能或其余公会与生产条目统计为新增转职技能。
* 逐帧保护沿用 CHR、ANI 的 DAMAGE TYPE 和角色临时保护。打断不会给下一状态遗留保护。枪弹多目标判定、随机抽样与观察席分支见 tests/test_gunner_piercing.py。22274 的定目标追加接触以独立的受体历史计数。其重复包、跨动作和换房身份复用分别在 at_ranger_twin_party_hits 和 at_ranger_twin_party 校验。

## 复验方式

工作区根目录下的 Python 需要项目的 tools、tests 可导入，并已安装本机 x86 测试依赖。测试程序和图像重打脚本不会联网。执行 cargo test 时应查看实际运行计数。脚本使用独立的临时账号库。

```sh
PYTHONPATH=tools:tests .venv/bin/python tests/test_at_ranger.py -v
PYTHONPATH=tools:tests .venv/bin/python tests/test_at_ranger_party.py -v
PYTHONPATH=tools:tests .venv/bin/python tests/test_at_ranger_touch.py -v
RUST_MIN_STACK=16777216 cargo test --offline --locked -p dnf-game --lib -- --test-threads=2 \
    ::at_ranger_ ::gunner_ranger_ ::gunner_ordnance_rx78_ ::gunner_ordnance_grab_ \
    ::gunner_ammo_ ::at_gunner_spriggan_ ::gunner_punisher_ ::gunner_common_ \
    ::at_mechanic_footprint_distance ::noirpera_apc_triple_clutch ::gunner_spitfire_support \
    ::at_gunner_common_cancel_inputs_five_weapons ::gunner_spitfire_dual_flicker \
    ::gunner_spitfire_impact ::gunner_ordnance_bbq_same_frame_peer ::at_launcher_roster_steyr \
    ::gunner_lift_shot_five_weapons ::at_gunner_rising_windmill_inputs_five_weapons \
    ::gunner_spitfire_room_contact ::gunner_rising_windmill_inputs_five_weapons \
    ::at_launcher_cross_crisis ::at_mechanic_crisis_hit ::gunner_launcher_steyr_monster \
    ::gunner_muzzle_positions ::noirpera_apc_headshot_parameters \
    ::gunner_launcher_cannon_monster
cargo test --offline --locked -p dnf-client --lib -- at_ranger --test-threads=1
```

[手机与队伍说明](at_ranger_touch.md)列出离屏操作与画面边界。离屏回放使用 Canvas::desktop() 的 854×480 和单独的手机宽屏画布，不测手机真机帧率。Windows 原版逐帧对拍、真机手感、跨设备组队、断网重连和决斗场全职业对战不在已确认范围。

## 运行结果和依据

* 最终游戏库测试程序 `artifacts/at_ranger/game-freeze` 使用当前项目源码和离线 Cargo 构建，SHA-256 为 `35948d441ce2223accf2062c597ff8b16cc7c9af4901fb76424f2c88d56f6b7c`。`final-108.log` 的女枪、跨职和共用机制 108 项与 `male-regression.log` 的皮甲专精和男枪觉醒 13 项均已通过。通过 `--list` 和测试全名核对，上述 121 个用例没有重叠，没有只编译未执行的条目。较早各批 71、104、108 项不再累加。并行工作区在构建后对其他模块的改动不在该批验证内。
* `artifacts/at_ranger/final-21.log` 的 21 项 Python 自动化全部通过。双枪极舞刃 6 项中的运行时检查使用同一份游戏库程序，匹配到 12 项。另有贯穿 3 项、共用技能 2 项、音速劫击 3 项、枪舞 5 项、隐匿切割与双鹰自动画质各 1 项。技能工厂、角度传播、上限、资源、逐帧保护和原版指令都在检查范围内。涉及 Rust 的检查与上面的 121 项有交叉。
* `artifacts/at_ranger/packed-final.json` 记录项目运行目录现有的 15 个增量包。at_ranger、at_ranger_dance 和 at_ranger_sonic 三组包含 53 份 IMG 和 50 份音频文件，逐一检查了 6 份清单和每个包的 SHA-256，还与回放的固定文件逐字节比对。94 的六种物件沿用现有资源。
* `artifacts/at_ranger_cut/final/audit.log` 在同一份客户端测试程序一次执行 10 项并全部通过。核验手机和桌面、双席组队等 538 张宽屏帧和 20 个枪舞动作报告。286 份清单、1074 个包以及指定偏移前后散列一致。修复前曾遇到弹药清单在运行中改变，此次对清单和对应资源同时固定并保留了校验。[触控验收](at_ranger_touch.md)区分了同帧重绘与跨次回放。两次运行中有 6 张洛兰队伍帧出现差异。`artifacts/at_ranger/party-grid.log` 核对了局部色差，其中包括场景上缘和地面。后续[洛兰双席跨进程复核](at_ranger_touch.md#洛兰双席跨进程复核)固定测试场景的粒子时钟后，两个独立进程生成的 6 张图逐一相同。
* [独立进程回放](at_ranger.md#独立进程回放)的 `processes-9.log` 使用一个开发频道和两个女漫游客户端。修正前，队长与队员的三次普通射击分别只在另一席出现两次和一次。修正后接收记录中的编号全部一致。加速时钟下部分物件创建与注销被合并到同一帧。最终以每步 40 毫秒复核，双方的活动物件集合也一致，终结动作后均已清空。
* artifacts/at_ranger/server-2.log 记录单个临时 Rust 频道和多个 Python 协议测试连接。test_master_authorization、test_dead_and_transfer 通过，覆盖错席被拒绝、召唤域、移交、死亡和经验分配。这里没有启动图形客户端。
* artifacts/at_ranger/mobile.log 记录 9 项公共输入和宽屏测试。独立按住、取消、重复触发、方向、映射、安全区和宽屏绘制均通过。artifacts/at_ranger_cut/stock/client-tests.log 另验证了技能环的剩余物品回填、两次接枪、蓄力与方向键。早期测试在进入回放前未回填材料余量，已按消耗通知补齐测试背包。
* artifacts/at_ranger/touch-context4.log 是使用项目开发频道和真正客户端进程运行 test_touch_context.TouchContext 的 test_female_gunner_down、test_gunner_down。两项通过，包含摇杆档位、按住、平射与下射弹种、滑铲和手势后跳。artifacts/at_ranger/phone4-dev.log 为 test_touch_party.TouchParty.test_four_clients，四个独立客户端实际组队、选择第四席、进入地下城、使用触屏技能并退队，1 项通过。该通用组队回放使用测试自带职业，不能据此声称四名女漫游已同时联机。
* 上述独立进程测试采用开发服务端的临时 SQLite，兼容两阶段登录和账号校验。普通未优化构建在并行编译时发生过超时，所有客户端仍使用原超时。通过的服务端为工作区 crates/server 的 opt-level=2、debug-assertions=yes 开发构建，保留正式认证逻辑。未在生产账户库中建角或改动数据。
* 最新增量客户端的 `artifacts/at_ranger/touch-1a.log` 中男枪下射通过，女枪下射在并行任务运行期间超过了 120 秒。`touch-female-final.log` 使用与 `processes-8.log` 相同的程序单独复验女枪，原时限内 32.782 秒通过。`phone4-1a.log` 的四进程触控队伍复跑在 52.475 秒内通过。测试所用秒数是脚本耗时，不是游戏帧率。

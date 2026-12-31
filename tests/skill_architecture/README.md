# 技能架构回归与双端对照

最初的回归使用旧版 `9349a4cdc556b3012057fe5e0f0dda323dafd7fa`。所有结果写入仓库根目录下的 `artifacts/skill-architecture/`，不会覆盖保存的 `baseline/`。依赖项目本地的 Citris-60 资源、离线 Cargo 缓存、Python 测试环境及项目已有的临时 MySQL 测试库配置。双端会运行频道进程和两份正式客户端，各用独立配置，在本机回环地址转发对等消息。

## 第五阶段

[三个试点](../../docs/skill-architecture/phase5.md)的改前基线来自迁移前的实际工作树，包含已落地的虎袭改动。保留的旧源码和指纹位于本机 `artifacts/skill-architecture/phase5/before`、`before.json`，固定输入结果位于 `before-results`。在仓库根目录执行以下命令。最后一条会新建隔离实例，要求本机保有该基线及临时 MySQL 测试环境。

```sh
.venv/bin/python -B tests/skill_architecture/phase4.py
.venv/bin/python -B tests/skill_architecture/phase5.py
.venv/bin/python -B tests/skill_architecture/run.py --base artifacts/skill-architecture/phase5/before-results
```

`phase5.py` 将主表编号对回生产函数内的实际调用。新增的 Rust 用例另由游戏库测试运行，筛选 `upper_slash_ack`、`gaebolg_switch_delivery`、`c4_stock_test::`。启动与退出、目标存活、接收资格、长按和逐枚引爆均由 Rust 断言。额外寻敌实战继续使用下方的 `contact.py` 和 `contact_report.py`。同一版本的失败记录和成功记录分目录保留。

## 复跑

在仓库根目录执行。首次使用第一条，在独立临时目录导出旧提交，登记同样的两组 Rust 测试并重建两版。第二条适用于已有本批 78 条轨迹和四场双端记录的本机。也可将目录替换为首次运行的 `replay-*/original`。只检查战斗和离屏回放时追加 `--local-only`。最初的 `baseline/` 只有 43 条轨迹，不能作为扩充输入后的完整基线。

```sh
.venv/bin/python -B tests/skill_architecture/run.py
.venv/bin/python -B tests/skill_architecture/run.py --base artifacts/skill-architecture/melee/baseline
.venv/bin/python -B tests/skill_architecture/melee_globals.py
.venv/bin/python -B tests/skill_architecture/global_functions.py
```

程序输出新建的 `replay-*/` 路径。先查看 `comparison.json`，再按用例名打开 `current/traces/` 和 `current/party/*/session.json`。每套构建的来源、资源、输入、工具链及可执行文件指纹在对应的 `source.json`。脚本检查用例发现数量、输入集合、每帧字段和席位事件。单独运行 Rust 测试时无需生成结果。

```sh
export RUST_MIN_STACK=33554432
cargo test --offline --locked -p dnf-game --lib -- --test-threads=1 skills_test:: mechanic_awakening ridge_upper_slash_with_additional_damage spitfire_tactical at_spitfire
cargo test --offline --locked -p dnf-client --lib -- --test-threads=1 skills_test::
cargo test --offline --locked -p dnf-protocol --lib -- spitfire_tactical
python3 -B tools/skill_capabilities.py --check
```

## 成员方法和回调

[成员清单](../../docs/skill-architecture/members.md)保留 58 类、883 条直接成员登记和 241 个回调调用点。用下列命令校验清单、复跑负例和分组探针。去掉 `--check` 可重生成成员清单，不改写主表。

```sh
.venv/bin/python -B tools/skill_members.py --check
.venv/bin/python -B tests/skill_architecture/member_index.py
.venv/bin/python -B tests/skill_architecture/members.py
for group in animation combat active events state timers
do
    .venv/bin/python -B tests/skill_architecture/members.py "--$group" || exit 1
done
```

负例只改内存副本，覆盖受体、同参重载、同目标重复登记、去前缀同名、业务调用退化为声明、回调返回和分支漂移。独立源码快照运行探针时可给 `members.py` 追加 `--source` 和工作树路径。为每份快照单独构建，保留 Cargo 日志和 `source.json`。在不同目录间搬动已编译的目标目录可能复用上轮的程序。应分别核实游戏测试库、客户端测试库和双端程序的来源。案例见[分轮验证记录](../../artifacts/skill-architecture/members/verification.md)。

## 文件组织

- [游戏库入口](skills/game_test.rs)复用房间夹具。[客户端入口](skills/client_test.rs)使用正式控制器、角色、场景、字体和 `Canvas::desktop()`。两个入口都只在已有测试模块内登记。
- [输入和快照](skills/support/replay_test.rs)与[战斗驱动](skills/support/battle_test.rs)共享。具体技能目录含独立 `input.json` 与 `*test.rs` 用例。见[鬼剑士通用上挑](skills/swordman/common/upper_slash/)、[机械师盖波加](skills/gunner/mechanic/gaebolg/)、[男弹药 C4](skills/gunner/spitfire/c4/)和[女弹药 C4](skills/at_gunner/at_spitfire/c4/)。
- 第二批新增 [鬼斩](skills/swordman/common/hard_attack/)、[前踢](skills/fighter/common/single_kick/)、[瞬踢](skills/gunner/common/fast_knee/)和[刺踢](skills/at_gunner/common/fast_knee/)共 35 条。[共同断言](skills/support/melee_test.rs)核对快捷键、指令、中断、附层、实际攻击框及命中。[收包测试](skills/support/melee_delivery_test.rs)独立核对攻击列、错误身份、异常参数和观察席不重复请求。鬼斩的攻击框来自动作的武器层，游戏侧夹具用 EQU 安装钝器 27900 或巨剑 27300 的原动作层，不另加装备属性。客户端由外观安装流程加载。
- [全局函数调用检查](melee_globals.py)复用 `tools/skill_globals.py` 的登记表与业务调用扫描。它列出调用位置，检查公共角色与近战代码中的职业分派，并单独核对收尾、浮空弹收招与装弹分支。近战和续招直接索引技能表会报错。另由 [全局函数回归](global_functions.py)覆盖男女枪手五类武器、三重控制、回旋后续优先级与同状态重入。
- [双端建角与按键](fixtures/party.json)、[启动与录包](drivers/party.py)和[比较](drivers/compare.py)互相分开。转发原始报文，分解可靠消息时保留批内顺序和重复标记。仅过滤同一席位、同一可靠序号的传输重试。
- [走近怪物的策略](contact/approach.json)只用于补充实战。[按键驱动](drivers/contact.py)根据实时脚底位置调整方向。[核验器](drivers/contact_report.py)追踪 13h 攻击、14h 实际伤害、15h 创建、C4 第二归属与 17h 销毁，检查两个客户端的最终受体 HP。怪物走位可能令技能打空。保留失败场次及输入，单独调查。

## 测量口径

固定回放用相同的角色配置、武器、技能等级、物品、时钟、种子、控制权、场景及按键序列。角色和怪物受击时钟分别固定。每帧比较可见状态、主体和附层、动作时钟、有效框、材料请求、MP、冷却、对象、命中、目标及消息正文。角色靶场还检查同步六阶段回调。离屏按实际 854×480 画布全量计算像素 SHA-256，抽取部分帧为 PNG，逐帧比较音频命令。没有采集扬声器波形。

双端按进入 Ready 的时点对齐，每 40 毫秒取样。控制席逐帧比状态、动作、帧号、有效框、MP 和对象。观察席逐帧记录状态、动作、对象与 MP，分别检查动作和资源变化顺序，并在 `observer_sample_differences_ms` 中保留所有不同的采样时刻。频道动态分配角色标识、地图和随机种子。跨场比较将角色身份映射到席位，拳的坐标相对出生点计算。另列 `exact_wire` 核对筛选出的原始可靠消息，包含七字节消息头，不含 UDP 聚合、ACK 和外层重传序号。该指标只覆盖对应技能的相关消息。`wire_detail` 逐条报告原始消息、消息头是否相同，`payload_offsets` 记录解码正文不同字节的零基位置。头中含有正文校验值。按 `packet_ms` 查发送时刻，按 `observer_detail` 查起手、状态、动作、物件与 MP 的采样差，不做移帧补偿。

鬼斩和前踢同场，瞬踢和刺踢同场。新场次额外校验按键、19h 剩余 MP、进入及退出两次 05h 的正文、攻击框和相对位移。状态参数使用 60 版原指令核对。双端只验证同场动作同步，实际掉血由固定房间和角色靶场验证。

双端保留完整的 10 秒记录。若随机房间中的怪物造成了额外受击状态，先用 `session.json` 的 HP、状态和报文定位，并保留原始记录。独立复测需沿用原输入、时间轴和断言，不删除多余的状态包。原版重复采集和本批结果见[单段近战验证](../../artifacts/skill-architecture/melee/verification.md)。

## 补充实战

已在本机保存旧程序和本次对照目录时可直接执行以下命令。其他环境将目录替换为刚才重建的 `replay-*/original` 和 `replay-*/current`。使用同一频道程序，旧版与新版分开运行。

```sh
A="$PWD/artifacts/skill-architecture"
OLD="$A/build/original"
NEW="$A/replay-5jutbcm2/current"
OUT="$(mktemp -d "$A/contact-XXXXXXXX")"
export DNF_TEST_SERVER="$OLD/dnf-server"
DNF_TEST_CLIENT="$OLD/dnf-client" .venv/bin/python -B tests/skill_architecture/drivers/contact.py "$OUT/old"
DNF_TEST_CLIENT="$NEW/dnf-client" .venv/bin/python -B tests/skill_architecture/drivers/contact.py "$OUT/new"
.venv/bin/python -B tests/skill_architecture/drivers/contact_report.py "$OUT/old" "$OUT/new"
```

补测保留每次实际按键。随机种子、移动路线、目标数量及各次伤害可变化，不能将不同房间的结果当成相同输入的逐帧对照。见[首次验证](../../artifacts/skill-architecture/verification.md)与[第二轮复核及复跑结果](../../artifacts/skill-architecture/review2/verification.md)。

## 第四阶段

按[职责和边界](../../docs/skill-architecture/phase4.md)先核对原始登记与生产接线。每行用 B 编号关联主表、原签名和调用者。以下检查还会在内存副本上交换同名参数、分支和返回读取，确认原表校验会拒绝错误合并。验收范围指实际 60 链路，不能替代运行验证。

```sh
.venv/bin/python -B tools/skill_capabilities.py --check --pe artifacts/squirrel60/0627/0627-static.pe
.venv/bin/python -B tools/skill_members.py --check
.venv/bin/python -B tests/skill_architecture/phase4.py --output artifacts/skill-architecture/phase4/acceptance.tsv
.venv/bin/python -B tests/skill_architecture/members.py --events
.venv/bin/python -B tests/skill_architecture/members.py --state
cargo test --offline --locked -p dnf-game --lib -- --test-threads=1 invalid_shot_keeps pull_final_step timed_events_reentry swordman_illusion wave_eye_shortcuts gunner_launcher_cannon at_launcher_overheat_toggle_and_gear skills_test::
```

本地第四阶段对照以包含前期改造的工作区快照为起点，保留两份源码清单和构建指纹。不能把带未提交改造的快照标成旧提交后作为 run.py --base 使用。本轮记录位于 artifacts/skill-architecture/phase4/verification.md。

### 男女弹药蓄力双端

[额外场次](napalm_party.py)在同一场分别使用地狱烈炎、光子爆弹。沿用现有频道、本机临时库和宽屏采样。独立指定两套已编译的客户端和服务端，分别采集到不存在的目录。例中 `before`、`accepted` 为第四阶段本地证据目录名，重新运行时应选新的输出目录。

```sh
D=artifacts/skill-architecture/phase4
for version in before accepted; do
    DNF_TEST_CLIENT="$PWD/$D/$version-results/dnf-client" \
    DNF_TEST_SERVER="$PWD/$D/$version-results/dnf-server" \
    .venv/bin/python -B tests/skill_architecture/napalm_party.py --record "$D/$version-new"
done
.venv/bin/python -B tests/skill_architecture/napalm_party.py --compare "$D/before-new" "$D/accepted-new"
```

检查 28 和 8 的实际参数、1Ah 松手时刻、运动包三个 DWORD 的相对坐标、定点爆炸三个 WORD 的相对坐标、母子身份、17h 注销和控制席逐帧数据。观察端的动作、物件和魔力各自核对跃迁，另存组合状态和原始采样差。旧版存在到包间隔变化导致的偶发漏收，这种记录会直接报错，需保留失败场次。固定间隔用例为 `napalm_peer_state_interval`，可按上文 dnf-game 命令单独筛选。

# 技能架构回归与双端对照

最初的回归使用旧版 `9349a4cdc556b3012057fe5e0f0dda323dafd7fa`。所有结果写入仓库根目录下的 `artifacts/skill-architecture/`，不会覆盖保存的 `baseline/`。依赖项目本地的 Citris-60 资源、离线 Cargo 缓存、Python 测试环境及项目已有的临时 MySQL 测试库配置。双端会运行频道进程和两份正式客户端，各用独立配置，在本机回环地址转发对等消息。

## 第十阶段

[入口、物件分派与公共能力复用](../../docs/skill-architecture/phase10.md)按原版核对、游戏层、房间、宽屏绘制和频道分组。默认运行这五组，逐名核对关键用例，保留日志到 `artifacts/skill-architecture/phase10/regression/`。原版组依赖本地 Citris-60 的 `raw-exe/DNF.exe`、Script.pvf 以及 Python 的 Capstone、Unicorn。频道材料使用仓库已有的隔离数据库夹具。绘制组在临时目录核对左右方向与画布尺寸。

```sh
.venv/bin/python -B tests/skill_architecture/phase10.py
.venv/bin/python -B tests/skill_architecture/phase10.py original game client
```

已有 wave-dance、第七阶段和第九阶段三份双席实录的工作区可另跑 `.venv/bin/python -B tests/skill_architecture/phase10.py recordings`。此组只读历史输入，逐席核对发射和接收。

## 第九阶段

[技能归属与测试隔离](../../docs/skill-architecture/phase9.md)沿用既有的 Rust 模块名和 Cargo 集成测试名。检查脚本沿模块声明跟踪各平台候选和测试挂接。生产构建可达的测试文件、未挂载的源码、内嵌用例或夹具、丢失的旧测试全名都会报错。单独注入临时副本的探针与常规测试分开计数。

```sh
.venv/bin/python -B tests/skill_architecture/source_index.py
.venv/bin/python -B tests/skill_architecture/phase9.py
.venv/bin/python -B tools/skill_globals.py --check
.venv/bin/python -B tools/skill_capabilities.py --check
.venv/bin/python -B tools/skill_members.py --check
```

比较两个版本时，用各自的工作区执行一次 `phase9.py --record 新目录`。脚本按 Cargo 构建产物运行 `--list`，拒绝覆盖已有清单。比较时传入两个绝对目录。全量执行与统计列表单独进行。

```sh
.venv/bin/python -B tests/skill_architecture/phase9.py --lists "$BEFORE" "$AFTER"
RUST_MIN_STACK=33554432 DNF_TEST_PYTHON="$PWD/.venv/bin/python" cargo test --workspace --locked --offline --no-fail-fast
cargo check --workspace --all-features --all-targets --locked --offline
cargo check --release -p dnf-client --features packaged --lib --bins --locked --offline
```

测试所需的 MySQL、运行档和本机资源按项目现有说明准备。若运行包经过处理，设置 `CITRIS_TEST_PVF` 指向同版原始 Script.pvf 后运行 `test_swordman.Swordman.test_sources`，同时检查原始证据和运行包中各个技能的实际内容。固定输入复用下节的回放与双端比较步骤，画面保持 854×480。

## 第八阶段

[技能公共能力与联机分派](../../docs/skill-architecture/phase8.md)的新增行为断言在 [职业与等级测试](jobs/phase8/) 和 [组队通知测试](../../crates/game/src/dungeon/battle/peer/tests/skill_effect_test.rs) 中。以下命令在仓库根目录执行。保留本机已有的离线依赖和 Citris-60 资源。

```sh
RUST_MIN_STACK=33554432 cargo test --locked --offline -p dnf-game --lib -- phase8
RUST_MIN_STACK=33554432 cargo test --locked --offline -p dnf-game --lib -- room_rest_all_jobs fighter_melee_neck_owner_and_late crusader_attack_contrition
RUST_MIN_STACK=33554432 cargo test --locked --offline -p dnf-server --bin dnf-server -- fighter_brawler_channel_throw summoner_sandor_gold summoner_material_transaction
```

三项试点的游戏与宽屏回放沿用 `upper_slash`、`gaebolg`、`c4`、`at_c4` 的既有 Rust 用例。旧版和新版分目录指定 `SKILL_TRACE_DIR`，用 [compare.py](drivers/compare.py) 的 `frames` 和 `screenshots` 比较完整轨迹与 PNG。不同源码副本分别构建并核对程序摘要。

本机工作目录为 `artifacts/skill-architecture/phase8`。比较已录制的自由时序双端会话时使用同一组输入，并给比较器一个尚不存在的输出目录。受控补测另以第七阶段的 `result/flush-after` 为基准，不能和自由时序数据混用。两类采集均使用隔离的本机频道和 MySQL 临时库。

```sh
.venv/bin/python -B tests/skill_architecture/phase7_compare.py result/net-after ../phase8/net-after ../phase8/verify-pilot upper_punch c4 hard_attack_single_kick grab
.venv/bin/python -B tests/skill_architecture/phase7_compare.py result/flush-after ../phase8/flush-after ../phase8/verify-controlled corona_baekho objects wall_aura charge
```

乱射与枪舞的 `objects` 组同时保留两种校验。两份正式频道的自由时序记录用 [Rust 双端实录复放](jobs/random_shoot_capture_test.rs)，逐席检查按键、出手、动作、攻击框、MP、物件与注销。输出 `objects.json` 保留两场事件和差异标记，`objects-replay.log` 保留逐帧记录。加 `--strict` 可复现原逐项比较。固定代理或固定轨迹始终沿用严格比较。

```sh
.venv/bin/python -B tests/skill_architecture/phase7_compare.py result/net-after ../phase8/net-after ../phase8/verify-objects objects
.venv/bin/python -B tests/test_stand_alone_wave.py -v
.venv/bin/python -B tests/test_at_ranger_dance.py -v
```

## 第七阶段

[公共层与职业职责](../../docs/skill-architecture/phase7.md)和[逐项调用关系](../../docs/skill-architecture/phase7.tsv)对应本次生产源码。工作目录是 `artifacts/skill-architecture/phase7`。基线由开工时的 `entry/baseline.json` 固定，改前源码取 `entry/original`。第六阶段 b6f 的两个测试程序和 final-bin 的客户端、频道程序仅在清单、输入、源码和摘要都相符时复用。这里不能运行 `run.py` 的默认 original 来构造改前版本。

从仓库根目录使用本机离线环境。以下命令只读取历史记录，采集或生成报告时要求新的输出目录。已存在的 `sweep-before`、`closing/audit-fixed` 属于开工版。`closing/claims-r2`、`merged/routes` 是引入三态接口后、装置职责收拢前的实测，只有该接口的拒绝与认领使用这两个中间对照。

```sh
source artifacts/skill-architecture/phase7/env.sh
python tests/skill_architecture/phase7_review.py
python tests/skill_architecture/phase7.py before verify-before
python tests/skill_architecture/phase7.py after verify-after --compare verify-before
python tests/skill_architecture/phase7_audit.py before verify-audit --only device_hit kalla
python tests/skill_architecture/phase7_close.py verify-final verify-audit closing/claims-r2 merged/routes
python tests/skill_architecture/phase7_followup.py before verify-followup
python tests/skill_architecture/phase7_followup.py after verify-followup
```

- [独立 Rust 测试](phase7)只在复制的测试模块登记。对照脚本核对原程序、源文件、输入和新增测试摘要。[分批运行](phase7.py)与[联合复核](phase7_close.py)对每组保留事件次序。运动包预筛另对开工版客户端表达式逐字核实，错归属须先被包头拒绝。[装置通知补测](phase7_relay.py)用独立 Rust 入口连接原测试的接收端，保留原断言与控制端。复跑时依次执行 `python tests/skill_architecture/phase7_relay.py before verify-notice` 和 `python tests/skill_architecture/phase7_relay.py after verify-notice-new --compare verify-notice`。
- [原始双端](phase7_party.py)的改前例为 `python tests/skill_architecture/phase7_party.py before verify-party-before`。第七阶段有多次合并，最终版应使用 `python "$S/result/party_driver.py" after verify-party-after`，从 `result/final-bin` 取两个程序，输出在 `result/verify-party-after`。每场一个随机 MySQL 库、独立回环端口、一个频道进程和两个客户端。原始场次包含 15 组双角色动作与 5 组主动近敌实战。实战的首次无正扣血也要留档，可用末尾的 `fight-antiair` 等参数单独复测到新目录。
- [正式比较](phase7_compare.py)用原规则检查按键、控制席、观察席、角色、报文、父子物件与每场八张 854×480 画面尺寸。示例为 `python tests/skill_architecture/phase7_compare.py verify-party-before result/verify-party-after verify-party-diff`。原回放 772 张离屏图另逐文件比较。双端不要求不同地图的截图像素相同。五组实战逐笔核对非 STUCK 的 13h 与 14h、原伤害、实际生命损失和两席最终生命。
- [受控采集](phase7_control.py)在临时源码载入原始首房、出生、系统时钟和怪物轨迹。[代理](phase7_flush.py)保留每步 40 毫秒的逻辑时间，等 NUDP 刷新再交付。复跑可用 `python "$S/result/control.py" after result/verify-clock corona_baekho objects wall_aura charge`，旧版前三场从 `flush-before` 取，蓄力从 `charge-before` 取。额外场次的输入核对包括原实录按键、出生、地图、种子及 track.json。受控结果与自由时序分别报告。
- 本机 `result` 内保留正式程序、输出、构建命令、源码指纹和逐组日志。[复核脚本](phase7_records.py)按原文件重新关联实际控制席和掉血帧，核对受控随机记录，`--db` 仅读取本地 MySQL 中本轮随机库的登记、连接、授权。原始记录不覆盖，执行命令和复测选择见本机 `artifacts/skill-architecture/phase7/verification.md`。

## 第六阶段

[六职业清单](../../docs/skill-architecture/phase6.md)的比较起点为 `0ce793440105ef5e708a6dcb8b7fb8d3135782bc`。程序直接使用该提交已登记的两个测试模块。新加的 [六组场景](skills/phase6) 和原有八组共 280 条轨迹，游戏库 171 条，客户端 109 条。另有 [职业交接用例](jobs)、[同帧装备对照](../../crates/game/src/jobs/fighter/common/throw/tests/grappler_tests/spike_clock_test.rs)和[抛投目标](../../crates/game/src/jobs/fighter/common/throw/tests/grappler_tests/throw_target_test.rs)。独立断言不计入逐帧轨迹数。分批编译、首次失败和实际留图见本机 `artifacts/skill-architecture/phase6/progress.md`。

### 职业清单与独立验证

`phase6.py` 复核职业联合键、当前函数、动态后缀、同名回调签名及选定调用位置。`phase6_records.py` 只读检查本机封存结果，要求保留本阶段 original、overlay、old-full、old-final、old-pull、robot-limit、b6f、final-bin 和登记过指纹的第五阶段参照。后一脚本会对照冻结提交、资源、实际程序和同一套轨迹。独立清单核对全部 jobs/**/*.rs、两个柔道家测试、注册文件及注入片段，另查女枪炮师扩展测试文件和机械师上限探针。

```sh
.venv/bin/python -B tests/skill_architecture/phase6.py
.venv/bin/python -B tests/skill_architecture/phase6_records.py
RUST_MIN_STACK=33554432 cargo test --offline --locked -p dnf-game --lib -- --test-threads=2 phase6_jobs:: fighter_grappler_spike_same_clock fighter_grappler_throw_body_target_scene pvp_damage_and_sub_pull
```

[机械师上限探针](phase6/robot_limit_test.rs)只接入临时副本的已有测试模块。复跑时使用 `.venv/bin/python -B tests/skill_architecture/phase6_robot.py 新目录`。可用 CARGO_TARGET_DIR 指向本次任务专用的共享依赖目录。两版均按男女枪手 27、28、29、63 四个编号，给角色写回 29 或 30 个已登记对象，再对比快捷栏预览、按键、耗蓝、出手快照、模板与时刻。没有修改正式程序或创建 30 个真实怪物。

默认 run.py 比较固定回放与既有四组频道。复测[新增七组](phase6/fixtures/party.json)时分别用每版的 DNF_TEST_SERVER 与 DNF_TEST_CLIENT 指向已建好的绝对路径，每个目录只能采集一次。以下用例展示复核已封存的首轮上勾拳与天击，以及第二轮蓄力对照。

```sh
P=artifacts/skill-architecture/phase6
.venv/bin/python -B tests/skill_architecture/phase6_party.py --case lift_swing --compare "$P/old-net/party" "$P/formal-1/party"
.venv/bin/python -B tests/skill_architecture/phase6_party.py --case charge --compare "$P/old-net/party" "$P/formal-2/party"
```

`--record 新目录` 使用已有隔离频道和临时数据库。定点和运动物件分别按 15h 的三个 WORD、运动掩码后三个 DWORD 核对相对发射位置，原始时刻、正文、通知顺序和其余参数保留。控制席逐帧比较，观察席比较跃迁顺序并单列采样差。乱射取实时随机姿势，独立实战可能严格不等，需同时查看原始 05h、创建、注销及固定时钟的 objects_2_9 和 objects_5_9。不能用物件数量一致代替逐帧相等。

### 联合复核补测

[独立驱动](phase6_followup.py)要求本机保留 `entry/baseline.json`、`original`、`b6f/check.json`、`net-final/random-shoot.tsv` 及 old-net、old-repeat、formal-1、formal-2 下的四份 party/objects/session.json。脚本将[测试文件](phase6_followup)接入两份临时副本，冻结两套生产清单，分别保存注入摘要、编译日志、实际测试程序和逐条输出。默认使用本阶段的 target 共享依赖。已有结果只能用 `--check` 只读复核。重新构建时换一个不存在的输出目录。

```sh
P=artifacts/skill-architecture/phase6
.venv/bin/python -B tests/skill_architecture/phase6_followup.py --check "$P/followup/paired-1"
.venv/bin/python -B tests/skill_architecture/phase6_followup.py "$P/followup/recheck"
```

乱射与枪舞分别按真实姿势、连续种子、原始观察席报文执行。第一组只通过已有时钟接口固定换姿抽样，不把同步骤的随机弹位当成原始弹位。第二组保留连续种子全部结果。第三组直接按采集顺序和时刻解码真实正文。其余测试覆盖光电鳗、双鹰回旋、男女枪同号取消、六职业的投掷及受身蹲伏。具体限制见[阶段说明](../../docs/skill-architecture/phase6.md#联合复核补测)。以上是进程内独立证据，原实跑失败和 11 / 12 的结论保留。

### 双鹰回旋、实际库存及光电鳗

本机保留 `phase6/live` 的 A 至 H 共八组实录。每场含独立的程序及输入指纹、两席逐帧快照、按键、对等消息正文与原字节、主背包读数及 854×480 留图。原始预跑 `first-before` 解析到了默认程序，未进入统计。以下命令只读原场次，第一条检查另建报告目录，第二条复核两份独立测试程序。需保留第五阶段 final-results、当前 final-bin、原始 0ce7934 源码与本地原版 EXE。

```sh
D=artifacts/skill-architecture/phase6/live
T=tests/skill_architecture
.venv/bin/python -B "$T/phase6_live_check.py" "$D/new-check"
.venv/bin/python -B "$T/phase6_contact.py" --check "$D/contact-2"
```

[核验程序](phase6_live_check.py)针对封存场次，既检查实际成功分支，也检查 D、H 的未命中和 G 的中断记录仍在。报告中 `strict` 保留整场原始差异，程序退出成功仅表示记录和列明的断言复核通过。[独立 Rust 碰撞测试](phase6/contact_test.rs)在两份临时源码内复用洛兰地图及原始战斗入口，去掉 `--check` 并换一个新目录可重新编译。

若需新采集，先建空目录，按下列顺序逐场运行。每次使用新的临时 MySQL 库，通过真实客户端按键，登录后只读主背包。不强制地图随机数。新增的实战要另存，首组的按键和位置也可能变化。命令中的 A、C、D 分别对应[接枪与实战](phase6_live.py)、[换席及冷却](phase6_stock.py)、[材料不足](phase6_guard.py)。B 与 C 同输入，E、F 使用本机 `live/owner.py`，G、H 使用 `live/close.py`，均只替换 D 的走位与按键时间，区间见核验程序 `guard_pair`。

```sh
D=artifacts/skill-architecture/phase6/live
T=tests/skill_architecture
R=$(mktemp -d "$D/repeat.XXXXXX")
.venv/bin/python -B "$T/phase6_live.py" before "$R/a-before"
.venv/bin/python -B "$T/phase6_live.py" after "$R/a-after" --replay "$R/a-before"
for version in before after; do
    .venv/bin/python -B "$T/phase6_stock.py" "$version" "$R/c-$version"
    .venv/bin/python -B "$T/phase6_guard.py" "$version" "$R/d-$version"
done
```

### 光电鳗 H 组受控复核

[调查结论和边界](../../docs/skill-architecture/phase6.md#光电鳗-h-组的两项差异)。以下命令复核本机记录，保留旧场次。最后一步另建目录。后续工作树在变化时仍按第六阶段的原始登记和 b6f 指纹检查。首次在新目录重建冻结的改后树可用 `phase6_h_frozen.py`，已有 `controlled/b6f` 时避免重复建立。

```sh
T=tests/skill_architecture
C=artifacts/skill-architecture/phase6/controlled
.venv/bin/python -B "$T/phase6_h_frozen.py" phase6_contact "$C/../live/contact-2" --check
.venv/bin/python -B "$T/phase6_h_frozen.py" phase6_h_damage "$C/factors-1" --check
.venv/bin/python -B "$T/phase6_h_wire.py" "$C/wire-1" --check
.venv/bin/python -B "$T/phase6_h_build.py" "$C/build-3" --check
.venv/bin/python -B "$T/phase6_h_clock.py" "$C/build-4" --check
.venv/bin/python -B "$T/phase6_h_step.py" "$C/build-5" --check
.venv/bin/python -B "$T/phase6_h_check.py" "$C/new-readback"
```

`net-2` 只固定本地伤害时钟，`net-3` 另记共享随机源并对照系统毫秒固定与未固定的情况。两轮都保留第二次 13h 和 14h 正文不一致的失败记录。`net-4` 以同一逻辑时刻决定战斗入口随机起点，要求两版完整技能正文及次序相同。ActorId 仅在核实发送座次与实际归属后按座次对齐。核验程序对每轮分别检查，不把预期失败记为整场通过。

若要在隔离 MySQL 上重新采集逐帧固定组，先用 `phase6_h_step.py` 指定新的构建目录，随后在仓库根按下列方式每种条件各跑一次。`before`、`after` 依次用于版本、原 H 房间种子来源、原 H 轨迹来源。日志目录必须尚不存在。

```sh
.venv/bin/python -B "$T/phase6_h_step.py" "$C/new-build"
for version in before after; do
  for seed in before after; do
    for track in before after; do
      .venv/bin/python -B "$T/phase6_h_step.py" "$C/new-build" --run "$C/new-$seed-$track-$version" "$version" "$seed" "$track"
    done
  done
done
```

## 第五阶段

[三个试点](../../docs/skill-architecture/phase5.md)的改前基线来自迁移前的实际工作树，包含已落地的虎袭改动。保留的旧源码和指纹位于本机 `artifacts/skill-architecture/phase5/before`、`before.json`，固定输入结果位于 `before-results`。在仓库根目录执行以下命令。复跑历史的 78 条场景时，应配套使用第五阶段版本的驱动和输入。

```sh
.venv/bin/python -B tests/skill_architecture/phase4.py
.venv/bin/python -B tests/skill_architecture/phase5.py
```

`phase5.py` 将主表编号对回生产函数内的实际调用。新增的 Rust 用例另由游戏库测试运行，筛选 `upper_slash_ack`、`gaebolg_switch_delivery`、`c4_stock_test::`。启动与退出、目标存活、接收资格、长按和逐枚引爆均由 Rust 断言。额外寻敌实战继续使用下方的 `contact.py` 和 `contact_report.py`。同一版本的失败记录和成功记录分目录保留。

## 复跑

在仓库根目录执行。首次使用第一条，在独立临时目录导出旧提交，登记同样的两组 Rust 测试并重建两版。如需复用本批完整结果，给第一条追加 `--base` 并传入首次运行的 `replay-*/original` 路径。只检查战斗和离屏回放时追加 `--local-only`。最初的 `baseline/` 只有 43 条轨迹，不能作为扩充输入后的完整基线。

```sh
.venv/bin/python -B tests/skill_architecture/run.py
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

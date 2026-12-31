# 女漫游的技能环、快捷栏和离屏回放

本项目移动端将触点映射至用户快捷键。Citris-60 只提供原职业动作和指令证据，未提供移动端界面或触控手势。以下检查的是项目触控和原角色逻辑之间的对应关系。

`tests/test_at_ranger_touch.py` 执行 `crates/client/src/action_test/at_ranger_touch_test.rs`。预置女枪、转职 1、觉醒 1、角色等级 60、背包无色小晶块，技能均由正式 `install_skills_with_equipment` 从本职业脚本读取。按键位置由当前 `Pad` 投影和技能环的 `geometry` 得出，轻点或划动经 `Pad::event`、`sample`、`Input::bind`、`CharacterInputBindings::sample`、`PlayerCharacter::update` 进入技能检查。所有动作转换经常规请求及本地通知，不手动指定派生状态。

| 技能 | 触控路径 | 核查项 |
| --- | --- | --- |
| 94 隐匿切割 | 普攻键 → 技能环选择刺踢 | 23、22265、切割出现与回收，被动不占用快捷槽 |
| 100 双枪极舞刃 | 技能环 → 变身 → 跳跃与普攻、Z、7、3、普通攻击、100 | 状态 45、51、46、54、52、49、55，跳射 22277 与 22273、22274，3 提前松开和按至动作结束，100 在原冷却内再次按下，耗材仅首次提交，结束后普通技能及冷却恢复 |
| 15 移动射击 | 技能环 → Z → 一指按住摇杆、另一指取消后再点 X → 松开摇杆 → 再次按 15 或跳跃 | 状态 27、转身、延迟发射和两种主动解除 |
| 51 双鹰回旋 | 技能环 → 仅在接枪的允许帧再次滑出 | 状态 41、22254、两次续投、消耗和回收 |

桌面画面统一使用 `Canvas::desktop()` 的 854×480 画布。左右朝向分别检查初始、变身、空中、蓄力、持枪、必杀及恢复，比较保留画布和整帧重绘，移除触控叠层作像素对照。快捷栏 `Scene::update_skill_slots` 与技能环 `Rings::sync` 的实际图标、禁用状态和剩余冷却逐项比较。触控手势为离屏输入，未涉及手机硬件、多端网络时延或原 Windows 客户端逐像素对拍。

## 手机视口和多指

移动射击追加 [手机视口](../resources/mobile-viewport.md) 中的 2868×1320 全屏用例。按 1043×480 投影坐标定位技能环、摇杆和攻击按钮，再从物理触点经过 `Canvas::pointer` 到达 `Pad::event`。窗口的 2496×1260 安全区未用于代替全屏宽高。分别检查环形取消、移动中第二指取消与重新点射、摇杆松开后位置稳定及主动退场。左右朝向另有桌面宽屏回放。

## 组队接收

`crates/client/src/dungeon/at_ranger_touch_party_test.rs` 经洛兰房间与正式队员装配建立控制者及接收者。两边独立加载武器、技能与角色状态。控制者使用键盘输入，接收者只由 `DungeonScene::receive` 解码 05、15h、17h 后推进。94 额外检查同一创建包重放与回收后重放不再生成对象。100 检查起手、双枪投出和终结，接收侧不得回发创建及销毁。组队回放与单人触控分别检查，未模拟手机到另一台设备的传输链路。

设置 `DNF_AT_RANGER_TOUCH_FRAMES` 可导出触控与组队测试帧，设置 `DNF_AT_RANGER_CUT_FRAMES` 可另存 94 的逐帧像素对照。Python 测试在各自的临时目录检查新生成图片尺寸，避免旧图误报通过。

## 执行与资源核对

`tools/at_ranger_replay.py` 可在项目根目录对整组客户端测试运行一次 `at_ranger` 过滤器。除触控与组队，脚本也复用 9 的两职业、五种武器、两种朝向和 35、10、26、51 的画面检查。每组有独立输出目录。运行前后分别核算所有含 `packages` 的清单、每个成品包、给出了偏移和长度的条目、PVF 和音频索引的 SHA-256。对包目录中未列入这些清单的文件单独比较前后摘要。回放期间清单或内容有变化时，保留诊断并退出。通过 `--binary` 指定已编译的测试程序时，`--resources` 应传入其构建目录所对应的 `dnf-client`。该工具不改变客户端挂载或文件校验规则。

```sh
.venv/bin/python tools/at_ranger_replay.py --output artifacts/at_ranger_replay
```

触控测试经 `GameUi::build` 在正式底栏之后绘制摇杆和技能环。技能设置页的图标另行查询，避免将该页快捷槽叠在移动中的角色上。按副本帧序使用本人视角、地图投影、角色镜头及 `advance_particles`。终结取连射、闪光缩放、独立图形及恢复帧。背包通知以实际提交的物品编号、数量和槽位更新剩余堆叠，下一技能仍经过正式消耗检查。

早期阶段记录保存在 `artifacts/at_ranger_cut`。首轮 10 项有 6 项通过，触控测试曾因缺少底栏层次或未回填背包而失败，枪舞回放遇到并行更新的弹药清单。触控校正后的阶段测试见 `second/client-tests.log` 的 94 和 `stock/client-tests.log` 的 15、51、100。组队 94、100 独立检查见 `party-first.log` 的 2 个通过用例。早期截图仅作问题复核。

## 51 双鹰回旋的自动画质

回放采用 `assets.effect_monitor.frame(assets.options.game.0[3])`、`world.particle_frame`、`ParticleScene::configure` 的实际档位。首次触控射击后投出双鹰时，自动档仍可能为 3。只用独立动作的默认画质检查会漏掉这一入口。脚本读取与命中、回收见[双鹰回旋](gunner-ranger-hawk.md)。

本机 Citris-60 的 `raw-exe/DNF.exe` SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。`B2D938…B2D95A` 把选项值直接写到 `114F90C`，含 3。自动档同时启用计时对象的 `+0C`，到 `BB7E30` 检查的时差严格大于 5000 毫秒才按帧统计改为 0、1 或 2。参见 [PTL](ptl.md)。`662757` 检查创建时的画质是否为零，以决定是否创建枪体残影。

`662A26…662A73` 为火花计时，与 OBJ 伤害的命中间隔分开。原程序在栈帧 `EBP-18h` 写入三轮时间，在紧邻的 `EBP-24h` 写入三档倍率。`662A5F` 直接以当前画质作为下标，值为 3 时读取 `EBP-18h` 的第一项。只在这个调用点存在该布局，未改变其它特效的画质。以原指令执行得到以下传给 `B2FA40` 的首参数，单位毫秒。

| 投掷轮次 | 0 | 1 | 2 | 3 尚未切档 |
| --- | ---: | ---: | ---: | ---: |
| 首轮 | 150 | 100 | 50 | 2500 |
| 第二轮 | 120 | 80 | 40 | 2000 |
| 第三轮 | 90 | 60 | 30 | 1500 |

`662FE7…663012` 对第三轮、计数减一后模四为零的分支，重新比较当帧 `114F90C` 是否等于 2。末轮亮光应使用最新档位。该处未证实自动档 3 会在进入此比较前自动当成 2。

`tests/test_at_ranger_touch.py` 的 `test_gunhawk_quality` 隔离运行上述 x86 指令，固定外部选项、计时、评分和对象字段，检查四种画质，5000、5001 两个切档时刻，12 组计时器参数及 60 组当前画质与计数变化。测试入口不连接运行中的客户端。日志保留于 `artifacts/at_ranger_cut/grade-test.log`。

## 固定资源回放记录

本节目录基准为 `artifacts/at_ranger_cut`。资源使用 `packed-1246` 内本项目已经按需重包的成品。核对范围为 286 份含 `packages` 的 JSON 清单、1074 个包和 5612 个指定偏移的条目。包目录其余 121 个文件另外核对前后摘要。原始客户端目录没有整体拷入。修正前记录 `latest` 与修正后记录 `repair` 的四份 `resources-before.json`、`resources-after.json` 的 SHA-256 均为 `09ea2965ff9da5a64a02e8084bc21da377133a57ddb17185a322d224a0b50451`。另在 `repair/shared-comparison.log` 对照运行时工作区的 274 份资源、音频清单及相应 911 份包，无差异。

初次运行 `latest/client-tests.log` 时，首组七项中触控 15 接 51 在自动画质 3 被拒绝，其余六项通过。35 等技能的独立项目、枪舞音频、两职业动画也通过。`latest/audit.log` 保留了这一轮的整体失败。`repair` 复用 Cargo 目录，保留 100 接收处理并增量同步 51 等技能的画质与动画回收修改，散列清单为 `repair/sources.sha256`。该次 `at_ranger --skip at_ranger_dance` 的八项均通过。分别读取 `repair` 的八项及 `latest` 的两项枪舞日志与新生成帧，全量比对结果见 `repair/combined-audit.log`。

- `repair/touch` 有 35 张。三张 `phone-walk-*.png` 为 1043×480，其余为 854×480。包括 94 与 100 组队六张。
- `repair/wide` 有 20 张 94 的左右帧，`repair/sonic` 有 117 张 35、10、26、51 的桌面与手机回放。
- `latest/dance-f` 有 184 张，`latest/dance-m` 有 182 张。两性各五种武器、两种朝向，各十份状态报告。以上两轮验收使用 538 张 PNG。

`AtRangerTouch.assert_twin_frames` 从两向的 `idle`、`rapid`、`burst`、`restored` 分别解码屏幕上部中央区域和左上角头像。连射的暗场低于起手前与恢复后的亮度，终结白光高于二者。头像内侧像素四次完全相同。这个检查与各时刻角色的状态、翻转类型、镜头和退出条件互相独立。

## 同一程序整组复跑

最终整组结果保存在 `artifacts/at_ranger_cut/final`，以该目录为准。执行 `tools/at_ranger_replay.py`，将 `--binary` 指向 `repair/bin`，`--resources` 指向 `iso/dnf-client`，在同一进程使用 `at_ranger --nocapture --test-threads=3`。运行程序的 SHA-256 为 `55bdcba6ea4689b729278e1ed7be22a04d47f40db186bd4bdce0bbfcab138a80`，`repair/sources.sha256` 文件本身的 SHA-256 为 `453360a384c3d6dca0c14921e4eed013f8db506d5ef427600c2fe83ddb2b3af8`。编译沿用隔离目录的调试配置，未用它测量正式运行帧率。

`final/client-tests.log` 记录 10 项通过、0 失败、633 过滤，耗时 227.48 秒。`final/audit.log` 中的宽屏检查通过，五组图片数量分别为 35、20、117、184、182，共 538 张，另有枪舞相关状态报告 20 份。前后资源摘要与上述两次一致。与分组回放相比，532 张图片文件逐字节相同，洛兰组队 6 张的画面像素有变化，当时未进一步定位，后续复核见本页末节。每一次的组队内部均验证接收流程、同帧保留画布与完整重绘像素一致，未以不同次运行的图片作为完全一致的参照。详见 `final/frames.log`。

## 离屏测试进程的资源用量

在未写出截图的条件下，用本机 `/usr/bin/time -l` 分别执行 `repair/bin` 的单个用例，`--exact` 和 `--test-threads=1`。两次均为 1 项通过。移动射击、双鹰回旋的 `measure-shared.log` 记录耗时 25.55 秒，最高常驻集 582336512 字节。双枪极舞刃的 `measure-twin.log` 记录耗时 20.21 秒，最高常驻集 520765440 字节。以上两份日志位于 `artifacts/at_ranger`，统计的是整次桌面调试进程，包括素材加载、全帧与局部绘制及像素对照，不能当作技能增量开销或手机实际内存与帧率。

### 洛兰双席跨进程复核

前述六对差异帧里，五张双枪图有 79,430 个差异像素位置重合。原回放在装入地图时未固定粒子时钟。现与其他职业场景回放一致，在 [setup](../../crates/client/src/dungeon/at_ranger_touch_party_test.rs) 装入地图前设置测试用的 ParticleRandom.clock，运行时不改。两个独立进程分别跑 at_ranger_cut_party 和 at_ranger_touch_party_twin，各自生成 854×480 的 cut、start、hawk、throw、finish、restored。复测 [A](../../artifacts/at-gunner-review/touch-a.json) 与 [B](../../artifacts/at-gunner-review/touch-b.json) 各六张，逐张 SHA-256 相同。这里只验证当前项目回放的可重复性，没有与原版实机像素对齐。

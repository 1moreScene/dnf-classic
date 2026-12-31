# 女漫游觉醒被动 94 隐匿切割

Citris-60 原程序 `raw-exe/DNF.exe` SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`，原 PVF 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`，项目 PVF 为 `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697`。地址为本地 PE32 虚拟地址。女枪表第 94 项指向 `skill/atgunner/veiledcut.skl`。普通五列全零，二次转职上限第 1 组（从零起）为 10、0，适用二次转职 1，购买 30 SP，所需等级从 45 起、间隔 3，技能数据上限 20。

## 动作与创建

读取旧状态处均排除 0 站立和 11 跑步。进入其余动作时仍须由职业的技能允许表、动作分派与前置技能判定是否实际可达。此处不会强制改变技能允许表。编号、列与条件由以下调用点直接给出。

| 入口 | 动作 | 等级列 | OBJ |
| --- | --- | --- | --- |
| 70DB35 → 70DB89 | 20 [4] 后撩踢 | 4 | 22263 |
| 70D2E5、70D4EC → 70D504 | 19 [3] 上旋踢 | 5 | 22264 |
| 70EA96 → 70EAB3 | 23 刺踢，包括三重控制衔接 | 6 | 22265 |
| 70DDCA、71CD62 → 71CD79 | 21 钉刺射试探仅记录是否衔接，22 后跳切换动作 13 才创建 | 7 | 22266 |
| 712CB3 → 712CD0 | 38 音速劫击 | 8 | 22267 |
| 70DB4A、70DB74 → 70DB89 | 20 [14] BBQ，70D92C…70D970 的抓取确认绕开创建 | 9 | 22268 |

`7010A0` 先经 4A8E70、+670 检查控制端和有效技能等级，再从 +6A0 获取本职业的 94。701100、70115B、7011A6、7011F0 用 562690 依次取列 0 至 3。14 字节小端附加区是概率列乘 D1CAE4 的单精度 0.1、WORD 等级、DWORD 毫秒、DWORD 出血攻击力。70122E 取角色等级，701240 的 562760 取表中对应列、类别 13，701264 减 100 作为创建参数。沿用角色的技能修正和决斗场换算，不对出血攻击力走固定伤害换算。

701270 → +2CC 的 4FA8F0，方向 4 由 4FA927…4FA937 换成当前方向。偏移为零，无 PTL。4FAA21 → 4FA3A0，4FA43F 与 4FA49B 的两份归属均为本角色，类别 2、15h。944CEE…94500B 解码和分派。下载目录 `源码/Citris60-Server-src-20261206.zip` 的 PeerRelayServer.cs 第 421 至 451 行按账户转发。席位、空闲身份、动作与参数复核由本项目接收端执行。

## 被动对象、命中和回收

[工厂登记实测](evidence/passive-lifecycle-exe.json) 中 610710 将六项传给 603B00。RTTI FE4618+8 为 CNVeiledCut，虚表 D85CEC。构造 49C040 后 5EBEF0 清 +214，禁用进攻方部分暂停，写 +5EC 的伤害加成，经 +80 取 ETC 0、+104 挂到 −1 层。无 4BA080 覆盖。六份主 ANI 均引用 `Character/Gunner/Effect/VeiledCut/veiledcut.img`。六份 ETC 均包含[原版二进制拒绝的图形效果 6](ani.md)，ADBF73 至 ADBFE2 失败，ADE024 标为结束。保留该项读取失败诊断，不移植文本特效。

D85CEC +374 → 603B60…603D89 读附加数据，查 +620 起的 3 个异常槽，选首个空值 18，装入 11 出血。603C52 将 WORD 无符号扩展。清原向量后以单项参数写出血攻击力，满槽时不覆盖。+1A4 → 4FD250 安装 ATK 运行副本。各自的 [weapon damage apply]、物理攻击、[damage reaction]、[hit info]、SCYTHE_MASTER 等保持 ATK 原声明。命中按主 ANI 的攻击框与独立历史，4AA6D0 → 4F9350 → 4F97C0 处理命中和贯穿。异常沿用 [4BA9B0、4BF9E0、4C4000](../resources/active-status.md) 的受体控制、等级抗性及 0Eh 同步。+194 → 4AAE90 和 4AAB70 的动画结束条件控制生命周期，17h 及观察端回收见[公共路径](passive-playback.md)。声明未引用子 OBJ、ACT 或 PTL。

以上为原指令、资源及已有公共路径的证据，未在原 Windows 客户端运行。

## 复核入口

- [at_ranger_cut.json](evidence/at_ranger_cut.json) 记录 14 段原代码、27 份脚本及转发端文件哈希、两份源包条目及重包条目。IMG 与 35 的 IMG 同由 `dnf-client/at_ranger_sonic-resources.json` 挂载。命中声取 `sounds/char/priest/weapon/scythe_master.wav`，见 `dnf-client/at_ranger_sonic-audio.json`。六份 OBJ、十二份 ANI、六份 ATK 保留在原档案路径。
- `tools/at_ranger_cut_evidence.py` 的执行窗口以原始 x86 分支分别验证旧状态 0、8、11、19，控制端、观察端、未学、等级 1 和 6、两种朝向、六组输入。192 次调用有 48 次到达 4FA3A0。原 603BE0 四次槽查找得到 0、1、2、无空位。脚本模拟外部查询返回值、目标对象和坐标，保留原指令的取列、扣减、序列化和方向处理，未执行整套客户端。
- `tests/test_at_ranger_cut.py` 对照记录并执行两个库的 Rust 用例。动作测试以普攻衔接快捷键及上旋踢接 Z，覆盖钉刺射未命中、确认后换装、改变测试等级列、中断与换房。接收测试加载 PvE 及决斗场两份模式声明，检查主次归属、重放、附加区、空槽和满槽。客户端另用洛兰队伍接收路径验证 05 → 15h → 17h，不向接收者注入动作。
- `crates/client/src/action_test/at_ranger_cut_test.rs` 的命中用例只把测试副本出血概率和等级设至保证触发所需值，检查相同切割遇到不同目标及再次遇到同一目标时的受体结算。画面用例取原 SKL 和 22265，每 10 毫秒推进一次，比较 854×480 的局部重绘与完整重绘，临时移走物件做像素对照。首轮检查每个步长，日常回归仅跳过没有变化的重复帧，同一个 ANI 帧内仍定时留样。
- 触控入口对照见 [at_ranger_touch.md](at_ranger_touch.md)。94 为被动技能，不占用单独触点。

## 离屏核查记录

`artifacts/at_ranger_cut/proof.log` 的原指令复核通过。`artifacts/at_ranger_cut/game-first.log` 保留第一轮 `at_ranger` 过滤器中 94 的 5 个游戏库用例结果。此处只计 94 的用例，其他技能分开记录。首轮 `at_ranger_cut_hits` 和 `at_ranger_cut_render` 通过。0 至 340 毫秒每隔 10 毫秒导出一帧，两向各 35 张，各有 9 种不同画面。起手、持续和消失对照分别见 `artifacts/at_ranger_cut/wide/cut-{false,true}-{010,320,340}.png`。这是本项目的离屏输出，没有原 Windows 客户端逐帧同步对照。

洛兰双席 `at_ranger_cut_party` 通过，日志 `artifacts/at_ranger_cut/party-first.log`，接收者画面 `artifacts/at_ranger_cut/party-first/party-cut.png`。Python 的 `AtRangerCut.assert_results` 分别读取 5 个游戏库和 3 个客户端用例的成功记录及本轮 71 张帧，见 `artifacts/at_ranger_cut/first-audit.log`。触控另见其独立回放。

## 固定清单后的验收

以 `artifacts/at_ranger_cut` 为基准目录。`latest/proof.log` 的 `test_original` 重跑原程序通过。`repair/cut-audit.log` 对照 `artifacts/at_ranger/final-game.log` 的上述五项游戏库检查及 `repair/client-tests.log` 的命中、左右绘制和洛兰组队三项检查，另有 `at_ranger_touch_cut` 验证触控入口。左右各 10 帧保存在 `repair/wide`，切割出现、消失、队友观察画面见 `repair/touch/{false,true}-cut{,-end}.png`、`repair/touch/party-cut.png`。每帧 854×480。游戏库和客户端按各自的日志分开计数。

最后使用同一份修正后的测试程序连跑客户端全部 10 项，在 `artifacts/at_ranger_cut/final/client-tests.log` 中再次通过 94 命中、绘制、触控和组队四项。最终 `final/wide` 的 20 帧与前述 `repair/wide` 对应帧相同，另见[组队图像的跨次差异和验收范围](at_ranger_touch.md)。

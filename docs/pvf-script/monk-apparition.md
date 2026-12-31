# 蓝拳圣使的幻影和天谴飓风

证据限于本机 Citris-60。raw-exe/DNF.exe，PE32 基址 400000，SHA-256 93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a。dnf-client/Script.pvf，版本 50325，SHA-256 a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697。地址、字段偏移为十六进制，技能、状态、物件与下标为十进制。S、L 分别表示从零起的静态列和有效等级列。以下为静态调用证据，不能替代联机和实机观察。

## 35 幻影化身与 36 双重幻影

* skill/priestskill.lst → ShadowBoxer.skl、DoubleShadowBoxer.skl，第二转职列。35 前置 2、3、78，36 要求 35 五级。75C3BE 在 +333C 为零（武器离手）时进入 75C473，75C4AF 更新 35。76701D…767083 在 FE8650 表中查指令并扣费，7670C1 读施法时间，76B644[35−7] 经 76B624 进 7671DF，出手 S1，动作索引 3。767206…7672CE 发送状态 10 的八项参数，两阶段均为速度类型 4。7762D1 根据技能号分派，77644D…7764BB 挂 start_01/02/03.ani，层号 2/1/0，播放 PR_SBOXER。7764C5 仅阶段 1 挂 end_01.ani 和 CNShadowBoxer。776748、77682D 单独登记 end_02/03.ani，纵深 +10/−10。
* 776523 → 77BB80 构造 DE4944。776544 清两列缓存。776577 取 L2（百分比），77659F 取 L1（固定），两者走 562760。先以 L1 × 100 ÷ L2 归一化，再由 S0 次 77BE80 写入固定量、L2−100。7765DA…776673 读 36 的 L1 和 L0，沿用首列固定量，额外倍率为 35.L2 × 36.L1 ÷ 100。77667D 读 S3 是否等于 1，7766A5 读 L0，7766F4 挂自身，头顶帧 45，无能力行。未在此链发现 S2 的独立消费。
* 5E1750 经 FDF3B4 核对 CNPriest，+333C 重新为持武器时调用 +64(0)。5E0B15 从 data/skill/priest.sd 取 sb shadow delay。5E16D0 → 5E1110 按 ANI、帧、反向标志和 200 毫秒间隔存储位置。5E1230 清理旧记录，5E13F0 对第 n 份求时间减 n 倍延迟，5E156B、5E161B 在相邻样本间插值。5E1652 按 Y 相对角色分前后，5E1100 → 5E09B0 按画质选择 AD8BD0 或 AD8030，第一份/后续高档透明度 120/70，低档 180/130，5E0AB6 另绘 body.ani。5E1320 清空旧记录，启动 S_BOXER_LOOP（声音组 10）。5E17C0 在余 80 毫秒时从两组记录各取点，5E1889 实例化 end.ani 放在 Y+1，5E17F7 的 ShadowBoxer.ptl 由 5E192E 将 Z 加 30 后经 5E1966 提交。
* 75A62C…75A6A1 在 start_02 到第 5 帧调用 AD7F30。出手由 4D9A80、AD6F00(4) 淡出，到角色第 4 帧停止。76BAB5…76BAF3 卸下施法层。5E1368 保存额外动作 3 的开头和 +CC。首次出手仍在状态 10 时，5E0EE0…5E10C1 只绘后层，按出手时间 +2D0C 的 0…30%、30…70%、70…100% 使 X 相对位置由 10 到 −100、保持、返回 10，两个影像的 Y 分别由 0 到 ±50 后返回，均用首份透明度。5E16F4…5E1732 离开首次出手后才进入移动轨迹取样。
* 9447F1 → 946C70 在本次命中的六个主回调和受体附加效果后依次分派 +3C。此处没有 STUCK 过滤。DE4944+3C → 5E0BC0 只接受持有者自身且 4700D0 三项有伤害的攻击，5E0C12 判控制。5E0C2F…5E0ECA 以 4FA3A0 创建 24007，参数为幻影数。15h 附加区依次为目标双 WORD、每份 DWORD 固定量与有符号 WORD 百分比差、交集中心 XYZ 三个 WORD、延迟 WORD、S3 标志 BYTE。615A65 → 5F9B60 → D6D06C+374 → 6AEB00 查目标并创建队列，6AEF15 存相对偏移，6AEF8F…6AF1DF 继承受击反应等 ATK 字段，标志为零时 +EC 归零。6AE82C 读 sb max distance。6AE9D0 定时到且控制端才调 6AE890，6AE8EC 比较目标相对上次位置移动和与来源的距离，6AE9A8 调 4FAF50，仅命中原目标。6AEA30 从两列弹出本次攻击，6AEA1F 在次数耗尽或目标失效时注销。6AE860 处理目标解绑。

* 77BB80 → 4725A0 → 578D60 构造基础附加，DE4944 的 +50 为 578F40，本技能传第三参零。5E13B0 卸载记录并停声音组 10。普通房间移动的 55073D 跳过 +35C，人物和 +333C 由[意念驱动](monk-driver.md)的换房路径保留。5E1750 的失效判断未见普通换图条件。项目保留 35 的原截止时间，撤旧地图轨迹及待定目标并中止跨房出手。死亡及退场恢复武器并撤销个人附加。房间切换瞬间的轨迹未作原版录像比对。

## 16 追击精通与同一追击对象

* 944736 → 75E7C0 → 75EEAD…75EF54 读取技能 16 有效等级。状态 28 的参数 56、58 和状态 32 的 31 依次对应 i 为 0、1、2，阈值取 CorkscrewMastery.skl 的 S[i]。达到时，75EF5A 判控制端，75EF69…75F20E 由 S[i+3] 决定攻击次数，每次发零固定量和 L[i]−100，延迟 S6 为 WORD，反应 S7 等于 1 为 BYTE。4FA8F0 传本体朝向，24007 的 4FA3A0 则传方向 4。24025 和 24007 均由 5F9B60 构造，按不同 OBJ 和 ATK 安装相同的 6AEB00 队列，B2FA40 参数为延迟、次数、false、false。
* 75F213…75F3A6 由双方按实际接触绘制 CorkscrewMastery/Hit.ani。75F25C 仅 58 取 DE5030 的 π/2，其余基角为零。75F27F 取 92B830(0) 除以 40 的余数减 20，按 D49950 将度换为弧度，75F2AA → AD8EB0 给每帧 +18 和当前缓存 +84 加同一偏角。51F090 登记在双方 Y 较大者之后，Y 相同取来源，X/Z 按交点中心，朝向跟随来源。使用独立视觉时钟，不推进命中种子。
* 75EA55、75EDB7 检查 STUCK，分别控制 33 的落地登记和 75 的牵引。75EAD0…75EC12 的 4 第一阶段未检查该位，HurricaneRoll/Hit.ani 取交点中心 X、Z，受体 Y，75EB87 取 92B830(0) 的奇偶决定朝向。16、35 同样不检查 STUCK。31 在 763262 切换本体攻击资料并重置命中历史，每段可重新触发。因 +268 先于 946C70，16 与 35 同时生效时，24025 在 24007 前登记。物件的命中不会再次进入主体分派。

## 37 天谴飓风

* HurricaneOfJudgement.skl，前置 58、63。75C6CB 开放，76849E…76850A 站立、奔跑或 77B770 的取消入口，状态 34 无参。76EE52…76EF44 取 character/priest/priest.chr 额外动作 22、攻击 19，停两轴、攻速，L0 以百分比调用 4D9B00，播放 PR_HURRICANE。763383、7633CF 取 priest.sd 的 hoj create frame index、hoj create x offset，跨帧只发一次，7633B9 区分控制端，7634EE 播 GC_03。4FA8F0 将方向 4 转成本体朝向再加相对 X。
* 76340E…7634E0 以 L1 固定攻击创建 24008，附加 S0…S3 四 WORD、S4 等于 1 的 BYTE、L2 DWORD。615A9F → 5F9CD0 → D6D404+374 → 6A91F0 安装。6A9745 按 S0 重置命中历史，6A97C4 到 L2 销毁。6A9340/6A93B0 在单次接触前后以 6A83B0 的分类 7、8、9 判定 S3 倍率，S4 和 4F98F0 共同控制 +EC。6A9540 等待 160 毫秒，经 6A93E0、4FB700 取可受击敌人，按距离、最大 HP 与重选修正比较。6A8E80 在物件控制端用两轴各自位移除 S1、S2 的较长时间换算速度，522130 写普通运动控制器。方向和重选周期取 hoj set direction term、hoj set target term。6A95ED 首次播放 HOJ_LOOP。
* 6A8DE0…6A90E2 登记状态 2，DC7FC8 和 DC7FD4 为 SpinCore.ani 三个实例各自缩放与纵偏，层 2；DustDown.ani/Up.ani 为 −1/3。6A98FD…6A9914 构造三套 HurricaneOfJudgement%d.ptl，6A96A4…6A9730 从物件 Z+25 分别发射。命中框来自 OBJ 的 Hit.ani。44ED65 → 108C42C 为 common/commoneffect/particle/dustmove.ptl，6A92A1 以立即数 0x78 初始化 +8C0 的 120 毫秒计时，6A9602…6A9688 到 160 毫秒后在物件 XYZ 发射。6A9890…6A98AC 还读取 priest.sd 的 hoj create dust term，写入另一计时器 +8E4。在 D6D404 对应更新函数 6A9540 中仅找到 +884 的转向、+8C0 的 DustMove 和 +89C 的重置命中历史三个计时检测，未见 +8E4 的检测。6A9574 在未满 160 毫秒时直接跳到 6A96A4，三条跟随 PTL 仍正常提交。
* 6A93E0 用 A4ADD0 的场景基准 HP。模式 3、10 用房间怪物基准，4、6、7、9 用本角色最大 HP，共用 Battle::scene_reference_hp。6A93F9 清空当前最优目标，6A94E1 的 hoj retarget distance bonus 针对本次扫描内与当前最优项相同的对象。6A95C6 将 +898 的 hoj set target term 存入 +8DC，比较 +894 的触发次数与 +8DC、+898 之和。6A9853 用 B2FA40 的 true、true 计转向，6A9234 的 S0 攻击周期独立用 false、true。
* 6A9340（+264）→ 6A83B0 → 470BD0 只判断目标类别集合中是否有 7、8、9 之一，命中多种也只走一次 4AE1F0。倍率来自 +8B0（S3 × 0.01），写攻击资料的 +1BC（对象 +3F0）。6A93B0（+26C）→ 5151A0 还原。S4 与 4F98F0 只写本次反应 +EC。项目在 dungeon/battle/hit.rs 的两个回调中调用 PassiveObject::hurricane_contact，保存后恢复原值。combat/damage.rs 的 damage_rate_percent 是实际伤害计算唯一消费点。30 神圣反击的 S2 由角色攻击公共入口 priest_category_attack 取得。角色攻击与 24009 都不处理 24008，三者复用 is_undead_devil_or_spirit 判定。

* 24008 主图复用 dungeon-monster-objects-resources.json 的 hurricaneofjudgement.img，DustDown、DustUp 和 ShadowBoxer 系列由 priest_monk-resources.json 提供。公共 DustMove.ptl 逐项指向 Dust1…3.ani，均用 job-resources.json 的 new_dust.img。GC_03、HOJ_HIT、HOJ_LOOP、PR_HURRICANE、PR_SBOXER、S_BOXER_LOOP 可由 priest_monk-audio.json 查到。命中声经原 ATK 消费，未作真机听感比对。

## 武器

35 入口和附加的持有条件由意念驱动改变。十字架、念珠、图腾、镰刀、战斧各自的装备对技能等级、速度、攻击和外观仍走共同消费，35、36、37 上述入口没有按武器种类下标选取另一组 SKL 列。37 入口不检查插地，武器离手前后均用同一 CHR 动作对，武器层服从角色实际持有标志。空手与换装时能否触发 13 依赖该技能自身的校验，不把武器类型缺失推断为已插地。


## 组队及验证边界

* Citris60-Server 的 src/Citris60.Server/Net/PeerRelayServer.cs（SHA-256 d280e3275d82076e7deb4e568e22e6ff334ba4eadee6a97a8186c24389c35d13）436…443、487…492 行登记目标、入队与顺序发送，并无替玩家重算技能攻击的分支。对等操作码用十六进制。状态 05、命中 13、定点创建 15、物件普通运动 04、移除 17 走现有[组队收发](../resources/party-combat.md)。
* 玩家或 APC 控制席创建，观察席用已接收的 13 保留受体、交点和来源 ATK，以 15 的归属、席位、物件标识、次数和逐字节附加区核对。24008 由状态 34 验证 15，只由创建席转向，04 经原普通物理接口回放。13 按所属物件和实际受体登记，观察席不因绘制幻影创建新攻击。控制目标的一席负责扣血。
* `tests/test_monk_apparition.py` 在隔离 x86 执行 7765A4、776620、5E09FC、5E0A3F、6A8E96…6A8FC5 及 75F25C…75F2AA。速度测试提供坐标与两轴距离，角度遍历三种起手的 40 个余数。对 6A9340、6A93B0 保留原分类查询和原分支，仅在浮点乘除入口计数并返回，S4 关闭。空类别、不匹配类别均为零，7、8、9 各自以及混合类别均一进一出。结果及片段摘要见 [同版数据](evidence/monk-apparition.json)。
* `dungeon/battle/peer/tests/monk_apparition_test.rs` 在洛兰生成两席，用同一怪物和种子控制变量，替换测试实例的运行时类别。校验 24008 的 15 和 13 去重、非目标控制者不改 HP、目标控制者实际扣血、倍率还原。另用 31 三段完整回调检查 16 与 35 的每段接触和来源隔离。客户端离屏测试使用技能环与摇杆，桌面为 Canvas::desktop()，手机为 20:9。以上均为本地自动化，未连接两台真实设备，未对原版运行画面逐帧验收。

## 复测

* `.venv/bin/python tests/test_monk_apparition.py` 比较本地 PVF 和同版 x86 输出与存档。仅在复核版本及变化后用 `--write` 更新存档。
* `cargo test --offline --locked -p dnf-game --lib apparition -- --test-threads=1` 覆盖十项用例。固定长度解码与动态接收分别验证 24007。24007 的方向 4 对应每份六字节加公共十三字节，24025 和 24008 用水平朝向。31 连击逐帧发三次 STUCK，每次接触有各自的 24025 和 24007。观察席重复 13、15 不会额外扣血，后续定向追击不触发下一轮追击。
* `RUST_MIN_STACK=33554432 cargo test --offline --locked -p dnf-client --lib monk_apparition -- --test-threads=1` 运行本机 UDP 重复投递和宽屏离屏测试。装备为默认空武器槽和五件 PVF 装备。测试按 35、37 的 SKL 校验已提交的材料数量，以模拟的扣料成功背包更新结束在途事务。未接入真实频道库存，设备间表现及原版逐帧比对分别需要另行验收。

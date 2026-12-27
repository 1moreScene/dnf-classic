# 战斗法师的武器边距、图像与音效

## 版本与证据

只读本地 Citris-60。PE32 映像基址为 `00400000`，下文指令地址均为 VA。PVF 版本为 50325。运行时直接读取 `Script.pvf`，没有把 ANI、PTL、CHR、SKL 或 OBJ 另存到安装目录。

| 来源 | SHA-256 |
| --- | --- |
| raw-exe/DNF.exe | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| dnf-client/Script.pvf | `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697` |
| dnf-client/audio.xml | `bbdb4aa8f37593ed597f2752840f2a298dcbb0309852abec98fc2f08b2e202fb` |

[指令和脚本清单](evidence/battle-mage-resources.json) 列出 212 条直接读取、索引表或模板展开结果。工具从指令末操作数取得地址，再按本版实际指针或索引读字符串。它还检查 `mage.chr` 的 [etc motion] 0–4、6–20，[etc attack info] 0–3、7–22，[weapon wav] 和 25 项 SKL 的 [skill preloading image]。此处把通用技能联动及 185 一并纳入依赖检查，学习资格另由技能表和职业逻辑决定。

| 指令或表 | 依赖关系 |
| --- | --- |
| 560FE4、561002 | 炫纹封印控件的 Interface/passive_sealing.img。560FDB、560FF9 分别压入帧号 0、1，虚表 +10 取图集，BAC6E0 取帧，每帧为 28×28。 |
| 5B5C4D…5B5C69，68B411、68B421、68B42A | 火、水、暗、光、无属性各有附加状态 PTL。追击爆炸从 FE66E0 取名称，DC3AA0 取每组条数 5、4、3、2、4。 |
| 68AE2D、68B383、68BFE4、734C13 | FE66F4、FE6708、FE671C、FE81E4 按同一次序读取五项声音。FE81D0 相邻的词条没有仅凭地址纳入。 |
| 7492FF…749596，5FBA9B、5ECC95、5FBB74 | 炫纹强压的 Charge、Smash、SizeUp，爆炸对象的 CHASERP_CRASH 和独立 Exp.ani。 |
| 748756、748AEB、748BE0，73C396、7491E1 | 圆舞棍的试探、命中、下砸，以及碎霸和流星闪影击各自的 Swing。 |
| 747DCD…748576，745132、74533B…7458C8 | 强袭流星打的前后层、蓄力和残影，以及煌龙偃月的枪体、球体和收尾。 |
| 7459E8…746770，73D45E、73D5DD、746BBD、746BDA、5B95B4 | 变身前后的施放、上升、闪光、独立主体与发光层、地面、状态图像、派生攻击与还原。 |

原对象表提供 23002–23006、23024、23028–23032、23037。脚本共 289 份，含 185 份 ANI、33 份 ATK、33 份 PTL、25 份 SKL、12 份 OBJ 和 1 份 CHR。预载和字符串引用只能说明存在资源依赖，不能单独证明分支可达、命中或层序。

### 翻转与时钟

在 72BAF0…754000、68A000…68CBE0、5B5BF0…5B6010、5B9280…5B9890、5FBA40…5FBE50 核对 4BA080 的直接 call，未在上述新增动作的图形挂接段发现主动写入翻转的调用。指令清单的 `direct_calls_4ba080` 可复查相邻分支。例如 68A1FE 属于带有 BlackHoleExp.ptl、NIGHTH_IN 的前一函数，68A212 返回，68A220 才开始下一函数。749A43 前有 BlackMantle 的 success_n/d，后接 WZ_BLACK_MANTEAU。这个范围不能排除间接调用。没有按图片名创建额外实例。装备附层沿用 4DBD90 的同号帧延迟，独立图形、粒子和实体仍由各自实例时钟驱动。

## 圆舞棍的试探位置

`748835` 读角色 +1DD4，`748853` 通过武器虚表 +154 取得 EquipmentAniSet 向量。非空武器先将 +3538 清零。每个元素步长 0x8c，经 `46EDF0 → 45E2F0` 取额外动作 6，经 `AD8030` 取帧下标 5，`74889B` 调用 `AD61F0(frame,1,1)`。空动作、缺帧和空图不会增加结果。+1DD4 是空指针时 `74883D` 跳过写回，沿用 +3538 原值，构造时 `72F247` 初始化为零。项目正常空手走默认装备，没有挂入武器层的实例按零处理。

`AD6370` 跳表第 1 项指向 `AD6285`，取 IMG 有符号 trim_x、ANI 横向位置与无符号纹理宽度之和。按帧横向倍率和原浮点比较、截断规则处理，水平或双轴翻转时 `AD632F` 递归取对边，与本边比较。逐层取最大值，保留下界零。`7488D3…7488F5` 以此值和 -41 挂接试探层，`748B5D、748B6D` 按方向减加到人物的世界横坐标。`748B80` 向命中图形传入高度 43。这里的测量不更改角色攻击框。碎霸和流星闪影击继续读各自的攻击框。

游戏端只对已登记的动作帧测量。装备更新先清除旧值，再由 `BodyFrames` 解出 EQU 变化、LAY、ANI 和 IMG 索引，读取元数据，不解压像素。客户端在 `ActorView::prepare` 使用实际展开的武器层和 `Frame::bounds`。两端复用 `dnf_pvf::appearance::image_path`、`FrameBounds::new` 和同一逐层比较入口。没有在攻击循环内打开 NPK。

[逐件原指令结果](evidence/battle-mage-weapon.json) 使用 Unicorn 执行 `748835…7488D3`。装备虚表 +154 提供预装载向量，源数据由 Python 独立读取本地重封包并解析图像链接，保留原枚举、动作和帧索引、边距和翻转函数。圆舞棍动作的完整游戏输入、判交、抓取和伤害不在这个原指令测试内。

| EQU | 图像右边距 | 最大攻击框右端 |
| --- | ---: | ---: |
| 33023 矛 | 160 | 195 |
| 33033 四层矛 | 172 | 200 |
| 33072 长枪外观 | 210 | 235 |
| 33324 棍棒 | 156 | 188 |
| 33622 魔杖 | 115 | 170 |
| 33925 法杖 | 151 | 180 |
| 33964 staff_dummy | 0 | 无层 |
| 34236 扫把 | 155 | 180 |

魔法师武器目录登记 596 件，其中矛 111、棍棒 116、魔杖 140、法杖 139、扫把 90。592 件可测，包括没有武器层的 33964。33043、33343、33643、33944 的 A/B 层原 PVF 缺失，保留 `equipment-runtime.json` 中的缺失记录。对可用的 20 个动作目录逐一检查。额外动作 17 的煌龙偃月主体 12 帧，装备 11 帧且全部空白。动作 19 的变身上升装备同样为空。两者的武器层都没有攻击框。没有补造第十二帧，也没有替换缺失的目录。34236 用于注入装备后的外观对照，穿戴资格仍由正式装备规则校验。

## 贝亚娜的待机主体与姓名

`7560A5、755F0B` 在挂接和解除贝亚娜附加对象时都以 −1 调用角色 +F4。魔法师表 DF304C 的 +F4 经 4086F0 写 +15C。重查规则与[怪物待机主体](monster-height.md)共用 4CBDCB。魔法师的 CHR 使用 ANI 待机，没有 +1B94 的 ACT 主体。于是 4CBE14 调用 +394 → 7AA210，72C270 检查变身附加对象，有效时取 +362C 的 StayNone，解除后回到 4BB450 的 +1AF4。AD8030 选主体首帧，AD61F0 取上边界。粒子宽度由 5AF5BB…5AF658 再次查询同一待机主体的左右边界，独立发光层、武器和受击框都不参与测量。

[变身原指令证据](evidence/battle-mage-teana.json) 中的 `height_cache` 使用同一角色两次失效后取得以下值。客户端在换装时重新登记常态主体，变身和解除共用角色切换入口。没有从贴图名推算固定身高。4E6D91 → 4B4B70 → 4B1BA0 的[昵称类型 1](../resources/dungeon-player-name.md) 经 +F0 读取身高。测试设 Y 为 340，比较 4B1BA0 返回值，后续文字布局另算。

| 主体与图像 | ANI 位移 | IMG 裁剪 | 纹理宽高 | 身高 | 粒子半宽 | 4B1BA0 返回值 |
| --- | --- | --- | --- | ---: | ---: | ---: |
| StayNone、supergirl.img | −250、−349 | 193、215 | 75×122 | 134 | 57 | 194 |
| Stay、mg_body0000.img | −248、−378 | 234、294 | 30×93 | 84 | 16 | 244 |

## 增量包与挂载

`battle-mage-resources.json` 与 `battle-mage-audio.json` 保存在本地 `dnf-client`。图像从 87 个依赖扣除正式已挂载的 21 个，合并其余 66 个。9 个来源中炫纹 20、贝亚娜 15、煌龙偃月 14、强袭流星打 5、魔法师公共特效 3、炫纹强压 3、圆舞棍 3、公共特效 2、技能界面 1。新增图像清单接入选角、地下城和含战斗法师的决斗场加载，声音清单接入正式音频数据库。派生指令的 SkillIcon.img 复用 GameUi 已挂载的 `skill-quickslot-resources.json`。重封包按内容摘要命名，路径、来源、偏移、长度与摘要以对应清单为准。

`DungeonScene::load_pvp` 也会直接装入 21 张复用图像所属的清单。测试 `test_duel_mounts` 仅使用该入口和基础职业清单，核对全部 87 张 IMG 的包内路径。`battle_mage_duel_grab` 对两份独立的 50025 号房间分别装载装备与技能，从两个朝向实际击中角色并回放抓取、翻转、枪身停留、逐次爆炸和结束阶段。每个抽样帧都与整帧绘制逐像素比较。

| 重封包前缀 | 条目 | 字节 | SHA-256 |
| --- | ---: | ---: | --- |
| battle_mage | 66 | 4107221 | `7238577eea81f0361f49ec678bcf8c5ab63a64c9d37fef147f1033bf384e6925` |
| battle-mage_sounds_char_wizard | 37 | 1413336 | `525da1235dd5242fccbd98722ad8a31996ea6e1369b822b1b73c5811883ded3c` |
| battle-mage_sounds_char_wizard_effect | 37 | 1743760 | `edd71043bb0dc4223aae013ec29b2450c22ebd80cee1ec7b3570c1844ae6f053` |

114 个声音根标签中已有清单提供 44 项，新增 69 项，展开随机组后新增 80 个标签、74 份 WAV。另 1 项 `74808F` 的 `RAIDP_CHARGE` 在本版 audio.xml 中未定义，保留 missing_roots。原有 `RAIDP_CHARGE_LOOP` 独立加载。

## 重跑

在项目根目录执行。资源工具会更新本地战斗法师清单与指定证据，验证脚本只读这些清单。

```powershell
.venv/Scripts/python -X utf8 tools/battle_mage_resources.py
.venv/Scripts/python -X utf8 tests/reference_battle_mage_weapon_exe.py
.venv/Scripts/python -X utf8 tests/test_battle_mage_resources.py -v
.venv/Scripts/python -X utf8 tools/verify_client_resources.py
cargo test --locked --offline -j1 -p dnf-game --lib -- battle_mage_poke_weapon_bounds --test-threads=1
cargo test --locked --offline -j1 -p dnf-client --lib -- battle_mage --test-threads=1
```

Python 分别核对原指令、脚本闭包、装备目录、重封包条目名称和正文，调用 Rust npk-tool 对每张新增 IMG 抽解一个非空帧，另对 74 份 44100 Hz 单声道 PCM8 逐个检查帧长和样本变化。客户端混音检查使用清单根标签，未逐个穷举随机分支。客户端另对 ANI 直接引用的 542 个图像帧检查解码，皮肤模板由正式角色展开。画面测试在洛兰房间用 `Canvas::desktop()` 的 854×480 画布逐像素比较保留画布与整帧。设置 `DNF_BATTLE_MAGE_FRAMES` 到空目录可另外输出 PNG。五属性炫纹使用接收席的 15h 对象正文、05h 状态与销毁入口，变身使用接收状态回放，强压从末击有效帧调用命中回调。该检查不代替发动者资格、实际联机时序、原客户端同帧截图或人工试听。

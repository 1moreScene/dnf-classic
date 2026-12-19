# 开场漫画与教学副本

## 运行和角色进度

按 README 配好 Citris-60 来源，先准备城镇、地下城、角色和公共 UI、声音资源，再执行 `python tools/opening_resources.py`。工具按 IMG 目录重新打包六本漫画、控制条与按键图。声音清单包含 `TUTORIAL` 和 `M_TUTORIAL`。运行时直接读取 Script.pvf 内的 DGN、MAP、教学文本引用、ANI 和 ALS。

来源 `ImagePacks2/sprite_interface_tutorial02.NPK` 的 SHA-256 为 `9d127a4e030d4026dba4719a1af0879b63194f9853c88146fe27b59616777f7c`。最后一个 IMG 后有 939 字节重复站点标识。工具先核对整包哈希和全部尾部字节，仅把目录覆盖部分交给严格重打包器。来源目录只读，其他包的校验规则保持不变。

- 角色库从版本 2 升至 3 时，一次性将已有角色的 tutorial_completed 设为 1。版本 1 先完成原有升级。新角色默认值为 0。
- 首次选择新角色，选角回复不含模块 30。角色同步后接收通知 136，发送 15，收到 `00 15` 后自动选取 10000。命令 16 成功直接接通知 28、29。登记模块 30，加载 61000，命令 40 后同步疲劳和加载结束。开场期间不发布街道位置。
- 断线时尚未登记 30 的角色可重进。已有 30 而未完成的角色在下次选角补齐 31。主动返回选角、提前回城和正常结束均保存完成状态。结束时复用回城处理，清理场地并同步房间，不扣疲劳、不施加虚弱。
- 漫画翻页或确认跳过后打开教学。跳过教学对话会结束当前引导链，角色仍在副本。击杀四只哥布林并收到服务器确认后打开救援对话 11，读完或确认跳过后发送 31 回城。提前回城也可直接用系统菜单完成。

## 画面和实操

- 9EEB50–9EEC5C 先画 MonoLayer，再把漫画帧按翻页位移绘制。核对六套 ComicCut 共 112 帧，帧尺寸均为 640×480，首帧的有效画面为居中的 616×462。其余页沿用同一边界，女神枪手索引 10 的左上角另有一个非黑像素。按项目要求，围绕 (320,240) 等比放大 640/616 倍去掉素材自带黑边，沿用原坐标绘制控制条与确认窗。该缩放是项目调整。
- 选角、加载、漫画之间续接指针坐标与焦点，漫画沿用入口页面的 CNRDCursor。正常帧为 Base.img 62，交给场景在所有窗口之上绘制。
- 按项目要求，教学模块 5、33、6、7、8、9 放行角色当前绑定的操作。角色继续经 CharacterInputBindings 采样和普通副本的角色更新处理，技能使用实际快捷栏、MP 与冷却。剧情对话、129 号跳过确认窗仍拦截操作。教学对话期间暂停敌人和双方命中，关闭后恢复。操作窗口内的输入范围和战斗暂停策略未与原客户端动态比对。

## 原程序依据

静态地址按 `raw-exe/DNF.exe` 的映像基址 0x400000 记录。SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。本地 Script.pvf 的 SHA-256 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。

| 地址 | 读取、分派和消费 |
| --- | --- |
| 4116DC–41173D、4353C9–435438、B23760、A79B80 | 选角读取已完成模块，检查 30，启动教学选图与模块登记。 |
| B25F66–B25FBB、99379F、9937D7、9EE690–9EE6F6 | 首房过渡、124 号漫画窗、125 号确认窗，关闭漫画后打开模块 0。 |
| 9EE710–9EE866 | 按职业索引选择 ComicCutSwordman、Fighter、Gunner、Mage、Priest、FemaleGunner。实际 IMG 页数依次为 20、15、20、19、16、22。 |
| 9EE8F0–9EEAEB、9EEB50–9EEC5C | openningcontroller.img 帧 0 和三组按钮，页面从半屏宽移入。 |
| 9EEDF0–9EF405 | 翻页、确认文字 0x1917、翻页声音、控制条移入移出。3 秒后开始音乐，单页超过 20 秒自动前进，末页等待操作。 |
| A0FF1C–A10269、A7A130–A7A1CF | 发言结束按 0 → 5 → 33 → 1 → 2 → 3 → 4 → 10 → 6 → 7 → 8 → 9 分派。A7A19C 减 5 后经 A7A71C 与 A7A6BC 两级跳表。确认跳过停止续接。 |
| 54FD66–54FDBC、A7A5BC–A7A628 | 检查场地敌人，打开模块 11，结束后发命令 153，模块 31。 |
| A141CC–A141D3、A0D773–A0D844、A0D1C0–A0D394 | TutorialImage.img 方向底图 7，四个方向每两秒切换，8 至 11 与 12 至 15 每半秒交替。冲刺在相对位置 (187,103) 播放 DashButtonLeft1.ani。 |
| A0DB36–A0DC76、A0D000–A0D0D3 | 模块 6、7、8 共用底图 0，动作键帧分别为 2/5、3/6、1/4。 |
| ADE095、ADA544、AE2530、AE2610–AE28EE、AE2978 | 追加 .als 后缀并分派脚本标签。AE1660、AE3040 处理别名和命令记录。 |
| ADE8CD–ADEA33、ADE710、AD9BC0 | 父动画帧触发子动画查找和播放。冲刺脚本首帧挂接 bl2、br1、br2，层号依次为 10、11、12，坐标与时间由各自 ANI 提供。 |

[ALS 标签表](../pvf-script/generated/types/als.md)列出本版全部四种标签。共享解析器读取归档七份脚本，窗口播放支持本次教学所需的首帧图层。其他场景的中途增删和独立绘制对象只解析记录，窗口不会提前执行这些命令。

服务端对照 `references/Citris60-Server/src/Citris60.Server/Handlers` 下 Core/CharacterHandlers.cs 188–202、367–387、413–416，Core/TownAndTutorialHandlers.cs 283–300、414–557，Dungeon/CombatHandler.cs 100–118、525–528。另核对本地 Citris60-Server-src-20261206 中 DungeonLoader.cs 1470–1509、CoreModels.cs 466、DungeonEntryHandler.cs 393、571–575、726–746 和 DungeonLoadingHandler.cs 121。教程 DGN 的首领坐标为 (-1,-1)，通知默认 (0,0)，选图按无首领处理。地图 NPC 63 取 MAP 位置 (1068,273,0)。

## 复核

```powershell
cargo build --offline -p dnf-client -p dnf-server
cargo test --offline -p dnf-pvf --lib als::tests::archive_scripts
python -m unittest discover -s tests -p test_opening.py -v
python tools/exe_disasm.py --range 0x9EE710:0x9EE867 --range 0xA7A130:0xA7A1D6 --range 0xA7A5BC:0xA7A628 --output artifacts/opening-exe.json
```

测试用临时角色库、正式频道与客户端离屏回放。六职业核对页数、翻页、取消、跳过、系统菜单返回及重选。用截图检查四边和指针，逐段教学按六职业的语言表换行分别核对，并回放方向键、双击冲刺、X、C、Z 和另一项初始快捷栏技能。键盘实战使用鬼剑士，读完赛丽亚两段致谢后核对回城。静态地址及回放不能证明与原客户端逐帧画面、鼠标热区和混音一致。

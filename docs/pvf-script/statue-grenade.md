# 妖变的石像与 CNGrenade

取证范围为 Citris-60。原始 `raw-exe/DNF.exe` 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`，原始 `Script.pvf` 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。以下地址为该版 EXE 的虚拟地址。角色手雷的附加参数另见 [枪手投掷与弹药](gunner-ordnance.md)。

## 发射与登记

堕落的盗贼（DGN 50）MAP 6204 的 `map/astraythief/o6201.map` 第一条怪物记录为 1082。其 `monster/statue/statue.mob` 的攻击槽 0 写有 `[throw frame]` 3、`[passive object index]` 30536、`[power]` 0 和高度 97。运动块 `PassiveObject/Monster/Statue/Particle/Grenade.ptl` 的 X 初速为 200、Z 初速为 100、旋转角为 0、30、0，重力为 1000，落地方式为 `[stop]`，没有 `[life time]`。MOB 已指定实例模板，PTL 内的 22236 不参与选模。

* 7C10E0 对应的 CNGhostStatue 使用虚表 E5B2BC。509BAE 至 509D6A 检查控制权和当前帧，帧号大于 3 才调用 +2CC。4FA8F0 处理朝向，4FA99F、4FA9B2、4FA9CF 写入发射位置，4FA9D2 调用 4FA610。按地图摆放，运动块起点为 (409, 211, 97)。15h 的创建参数为 0，附加区为空。
* 944CEE 的运动创建经 944E4A 进入 610710。30536 走 6180F6，618112 调用 5F7950，虚表为 D697C4。49C132 调用 4ADF60 时保留实例模板号于 +874。6753E6 检查模板号并跳过 ETC 攻击力覆盖，675489 请求状态 2，67549B 通过 +1D8（43E640）读取 `grenadenone.obj` 的 `[int data]` 槽 0，将 1500 写入 +87C。运动块寿命保持零。

## 飞行、滚动与爆炸

675050 先推进通用物件。675081、6750C4 在飞行状态且高度不大于零时请求状态 3。675642 使用 ETC 0 滚动，将 X 初速减半，以高度 1、Z 初速 100 重启运动块。674B20 处理后续衰减和 09h。6750F4 读取从发射起算的引信，到 1500 毫秒请求状态 4。675120 的短引信接触分支要求引信小于 1000 毫秒。

6754C0 分派状态。675532 读 +874，30536 在空中和地面均以 +FC 安装 ETC 1 `GrenadeNoneBomb.ani`，再以 +104 把 ETC 2 `GrenadeNoneBombEffect.ani` 挂在 -1 层，无角色尺寸附加参数。675628 调用 537A00(0)，再经 +1A4 安装 ETC ATK 0。飞行和滚动只有受击框。爆炸首帧的三个攻击框中，第一块为 `[-92, -15, -15, 184, 30, 30]`，`GrenadeNone.atk` 的基础魔法伤害为 500。负一层没有攻击框。主体有九帧，每帧 70 毫秒。6750B2 在主体结束后请求 +170(0)，控制席发送 17h。

实际挂载的 `Character/Gunner/Effect/Grenade/` 目录下，飞行与滚动引用 `none.img` 的 0 至 3 帧，主体引用 `Boom/fire-none.img` 的 0 至 8 帧，附层引用 `Boom/bumb-dodge.img` 的 0 至 3 帧。按 [客户端挂载清单](../resources/client-img.tsv) 在本地 NPK 解码这些帧，均有图像数据。

## 验证范围

* `.venv/bin/python tests/test_statue_grenade.py` 从原表读取 MAP、MOB、OBJ、PTL、ANI、ATK，隔离执行原版发射、工厂、构造、引信和选层代码。位置、音频、动画对象和网络接口按测试输入替代或截获，检查真实调用参数。
* `dnf-game` 的 `statue_grenade_natural` 在 6204 使用原始摆放，固定随机种子和受体站位，让 AI 自选攻击，检查发射、扣血和回收。`statue_grenade_party` 指定攻击槽，在两席间用 NUDPCore 回放 15h、05h、09h、17h，检查错误运动块、错误发送席、重放、两端攻击框和生命变化。双席用例把两个受体移到滚动终点，伤害由普通投射物与本席受体判交结算。
* 以上验证覆盖隔离原码与 Rust 本地回放。未对运行中的原版客户端逐帧比对，也未做跨机实战抓包。错误包拒收属于项目校验。

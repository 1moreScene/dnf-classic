# 女神枪手共用的两处音效

核对 Citris-60 交付版。反坦克炮的 `DIFFUSION_GUN_EX` 和机械改良的 `POWER_UP` 都没有进入原版混音器，原因分别在样本查找和事件查找。反坦克炮另有能播放的 `DIFFUSION_GUN_CHARGE`。结论仅适用于这些独立请求，同帧的命中声、语音和其他物件音效各自查表。

| 依据 | SHA-256 |
| --- | --- |
| `raw-exe/DNF.exe` | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| 来源和项目的 `audio.xml` | `bbdb4aa8f37593ed597f2752840f2a298dcbb0309852abec98fc2f08b2e202fb` |

## 登记和查找

`44DC52…44DC66 → BE9AB0` 读取 XML。`BEE440` 初始化，虚表 +8 的 `BF02C0` 解析属性。`BEC170` 建立 EFFECT，虚表 `EF19E0` 的 +C 指向 `BEC410`。该函数经 `BEDF30` 取 FILE，在对象 +2C 保留原路径。`BE9D03` 取 ID，经 `CA2C50`、`BEAB20` 和 `403410` 保留实际字符长度。`BE9DD8` 调 `BEA420` 查重，`BE9DF8` 调 `BEA640` 登记。`44DCC2…44DCDD` 为 `SoundPacks/` 调 `B81F80`，声音管理器 +1AA0 指向包管理器。

下表四次调用的分组都是 −1，另两个参数都是 0。虚表 +118 指向 `4A5F60`，对象 +168 启用后用 +48 取得身份，带上 +16C 的位置调用 `BEA100`。在设备启用、音量正常、无延迟的条件下实测如下。

| 请求 | 原调用点 | 结果 |
| --- | --- | --- |
| [机械改良](gunner-mechanic.md)施放者 | `7288C6 → 7288CD` | `D45AF8` 为无空格的 `POWER_UP`。XML 第 1725 行 ID 的第九个字符是空格 U+0020。精确查找失败 |
| 机械改良受体 | `5B3F0F → 5B3F14` | 从附加对象 +4 取受体，参数同上。两次均在 `BEA139 → BEA420` 返回空指针后经 `BEA140 → BEA1C7` 返回，未访问 WAV |
| [反坦克炮](gunner-launcher.md)爆炸 | `67B7F5 → 67B835 → 67B020`，`67B046 → 67B04B` | `DC1A1C` 的 `DIFFUSION_GUN_EX` 命中 XML 第 4182 行，声明的文件查找失败。请求在 `67B053` 的控制权判断之前 |
| 同一类物件命中后的蓄能 | `67BF50` 内的 `67C119 → 67C120` | `DC221C` 的 `DIFFUSION_GUN_CHARGE` 对应 XML 第 4181 行，找到原包及正确偏移、长度，进入 `BE8A90` |

## 样本、回收和混音

`BEA1C2 → BEA000` 经 +8 调 `BEBE50`，后者以 FILE 构造请求。`BEBEA9 → BEAD70 → BEB050` 在冷缓存及已挂载 SoundPacks 的条件下经 `BEB19E → B82A20 → B82210` 查包。类型 1 使用声音目录，`B82250` 和 `BC7BC0` 处理斜线及大小写。`B8226D → B83190` 对完整路径计算哈希并比较字符串。

- 爆炸声查找 `sounds/char/gunner/weapon/diffugun_ex.wav`。原目录只有近名 `diffuguna_ex.wav`，多一个 a。包查询返回空串，`BEB1FF → BEB2D4` 在 `BEB2DC` 将声音管理器 +1A4C 置 4。样本为空，`BEBEB6` 调 `BE81B0` 回收请求，`BEA097` 跳过混音。未观察到替换文件、转查散装文件或重抽其他事件。
- 蓄能声查找同目录的 `diffugun_charge.wav`。经 `B83090` 取得包名，`BEB254…BEB28F` 检查长度及文件边界，`BEB2AE → CA2F3C` 使用原包偏移和 42,988 字节长度。返回有效句柄时 `BEA0E6` 进入 `BE8A90`。后续播放链见[公共音频](../resources/audio.md)。

来源目录按扩展名大小写不敏感扫描全部 749 个 NPK，共 99,382 条，其中 SoundPacks 46 个、5,634 条。核对 WAV 正文和目录，没有同名散装文件。`sounds_effect.npk` 的 `sounds/effect/power_up.wav` 确实存在，共 31,508 字节。两份枪械样本在 `sounds_char_gunner_weapon.npk`，近名样本为 83,954 字节。保留原 ID、原 FILE 和缺失记录。

## 项目处理与验证范围

`jobs/common.rs` 和 `dungeon/battle/mechanic.rs` 分别提交施放者、机器人请求，`passive_object/launcher.rs` 提交蓄能和爆炸请求。现有 `audio/database.rs::unavailable_samples` 只接受清单明确缺失且 XML 唯一声明的样本。`AudioProcessor::play` 对已核实的未登记事件返回，`start` 对 `Kind::Unavailable` 结束本次请求。其他未挂载事件仍报错。公共打包器 `tools/audio_resources.py` 分开报告未登记 ID 和缺少的 FILE，清单格式、原始音频及运行时分派不变。

```sh
PYTHONPATH=tests:tools .venv/bin/python -m unittest -v test_gunner_audio_paths test_gunner_mechanic_sound test_at_launcher_rebuild
cargo test -p dnf-client --lib gunner_missing_audio
```

`tests/reference_gunner_audio_exe.py` 在隔离 x86 中执行原 XML 行、登记片段和各 +118 调用点直至返回。原包扫描独立完成，每次向原查找器提供实包中一项及所属包的目录节点，爆炸声专门提供近名文件。测试提供系统字符转换、内存、对象身份读值、文件接口及音频设备边界。有效样本核对加载模式、包名、偏移和长度后提供句柄，记录至混音入口。未启动完整 Windows 客户端或原版声音设备。Rust 测试从对象音效队列进入实际混音器，检查静音不占通道、不排队、不重抽，不打断可播放的蓄能声。此项不覆盖跨设备实机听感。

# 2026-12-11 NPK 条目删除记录

用户在获知 23 个 ANI 仍直接引用该 IMG、删除需要重打包之后，明确确认删除，并要求重打包作为维护 skill，不进入项目运行时。

已使用个人 skill `$dnf-npk-maintenance` 完成删除。代码位于 `~/.codex/skills/dnf-npk-maintenance/`，包含 `SKILL.md`、格式证据说明及独立 Python 重打包、删除、验证和恢复脚本。项目 Rust 仍只实现读取器；项目新增 Python 代码只负责版本记录及原始备份核对。

## 实际修改

| 项目 | 值 |
| --- | --- |
| 来源包 | `client:ImagePacks2/sprite_monster_act8_congcong.NPK` |
| 移除条目 | `sprite/monster/act8/congcong/congcong.img` |
| 原条目索引 / 偏移 / 长度 | `0` / `3220` / `66850` |
| 原条目 SHA-256 | `b87d9a94633e6bed3dcb60bfea099855f556e183899634f47c55a2fc2096bf1f` |
| 修改前条目数 / 字节数 | `12` / `372110` |
| 修改前 NPK SHA-256 | `0d366b8a868a1aea5b581640696010a98ce8589eda19ef3d6d856fbe048ae376` |
| 修改后条目数 / 字节数 | `11` / `304996` |
| 修改后 NPK SHA-256 | `f6b2d24d33f1035e34030be85042f8c965854272a6f19a17b6074e4358546f9e` |

减少的 `67114` 字节正好等于一个 264 字节目录记录及 66850 字节 IMG 正文。其他 11 个条目的顺序、完整编码名称字段和正文逐字节保留，目录偏移重算。目录之后的 32 字节不解释区域逐字节保留，没有猜测其含义或添加校验算法。

维护工具依据固定 EXE 已核实的读取契约生成新包，未定位可确认的原 NPK 写出函数，不把脚本称为恢复出的官方写入器。没有执行原客户端或证明游戏运行结果。

原包完整备份在客户端和项目目录之外。本机路径存入不纳入版本管理的 `config/npk-maintenance.local.json`，维护事务记录为 `artifacts/congcong-removal-receipt.local.json`。恢复须匹配当前包的修改后哈希并使用 skill 的 `restore`，不会删除备份或记录。

## 版本和回归验证

[原版本清单](citris60-1.1.0.json)及[原始调查](../resources/npk-img-scan.json)保留不变；新修改逐项记入 [npk-maintenance.json](npk-maintenance.json)。记录绑定原清单文件哈希，并列出全部保留条目的修改前后偏移、长度和正文哈希。

`tools/npk_source_state.py` 仅供开发验证使用：核对修改链、当前包哈希、条目确实消失及保留正文一致；需要重现原异常的测试则读取经过原清单哈希核对的备份。它不执行 NPK 写入，也不改运行时解析行为。原 `congcong.img` 仍必须在第 38 帧按普通边界规则报错。

后续换机整理将此回归测试改为读取 `dnf-client/regression/congcong.npk`。新包通过维护 skill 只选择 `congcong.img` 重打包，共 67,166 字节；IMG 的 66,850 字节正文及 SHA-256 与上述原始条目一致，名称密文和 32 字节不解释区域逐字节保留。原包、条目和新包的固定哈希及偏移见 [npk-regression.json](../resources/npk-regression.json)。项目测试不再读取旧电脑的 `config/npk-maintenance.local.json` 或维护事务记录，也不依赖完整原包备份。原备份和事务记录仍保留，供本次历史维护的恢复使用；本轮未修改任何来源 NPK。

维护工具的同一份代码已随仓库保存到 [.agents/skills/dnf-npk-maintenance](../../.agents/skills/dnf-npk-maintenance/SKILL.md)，素材构建默认直接加载仓库内脚本，个人 Codex skill 不再是换机开发依赖。

维护 skill 的 9 项测试通过，涵盖条目选择、名称和正文保留、偏移重建、未知布局拒绝、替换失败保护、外部备份和精确恢复。替换前的候选包也通过独立 Python 与 Rust 读取器逐项交叉验证。

当前源目录应有 749 个 NPK、99,381 个条目、93,747 个 IMG，原来通过解析的 16,125,268 条帧记录不变。当前源包的扫描应返回 `0` 且没有 IMG 诊断；原备份的异常回归仍明确失败。运行：

```text
.venv\Scripts\python -X utf8 tools/verify_npk_img.py
```

严格对照原始整个客户端快照的 `tools/version_manifest.py --check` 仍返回 `1`，本次核对只发现两项差异：本记录中的 NPK，以及此前已存在的新增 `minidump.dmp`。原快照未被覆盖，也没有删除该转储文件。

## PVF 引用

`Script.pvf` 未修改，SHA-256 仍为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。删除前扫描全部 140175 个 PVF 条目，找到 23 个可完整解析的 ANI，其图像表直接引用目标路径，完整名单保存在版本修改 JSON。删除没有改写这些引用，因此这些路径目前不能在源 NPK 中解析到该 IMG；没有以占位图、其他资源或解析兼容规则替代。

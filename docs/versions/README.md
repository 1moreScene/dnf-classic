# Citris 60 版本清单

`citris60-1.1.0.json` 固定本次使用的本地文件字节版本，不把目录名当作官方版本证明。

- `client`：`Citris60-1.1.0-full/Citris-60` 的全部文件，包括 NPK、PVF、EXE、DLL、字体及附带报告，仅计算哈希，不复制资源。
- `server`：用于核对 PVF 封装、脚本文法和联机实现的指定参考文件，不作为游戏素材来源，也不将适配代码视为未经修改的官方行为。
- `workspace`：项目中的 `raw-exe/DNF.exe`。

清单内路径相对于来源目录；本机绝对路径放在不纳入版本管理的 `config/sources.local.json`。清单不含生成时间，因此相同输入应生成完全相同的内容。运行日志、配置也属于这次快照，之后发生变化时校验应报告差异，不能自动更新基准。

换电脑时用 `python tools/configure_sources.py --client 本机Citris-60目录` 重新生成配置，无需迁移旧配置。当前使用的 9 份服务端参考文件已逐字节保存到 `references/Citris60-Server`，默认使用这一目录；其长度和哈希仍由原清单约束，没有更新原始基准。该目录不是完整服务端副本。环境变量 `CITRIS_CLIENT`、`CITRIS_SERVER` 可临时指定来源，相对路径统一以项目根目录为基准。

`.gitattributes` 对这一参考目录设置 `-text`，保留原字节换行，避免 Git 检入或检出时改变快照哈希。

## EXE 来源与证据范围

本次实测项目的 `raw-exe/DNF.exe` 与客户端的 `DNF.exe` 哈希相同，且对应 `DNF.cleaned.report.json` 声明的清理后输出。客户端的 `DNF1.exe` 对应报告声明的输入哈希。

附带报告将产物标为 `static_protector_cleanup_candidate_not_gameplay_validated`。本阶段独立核对文件长度、SHA-256、PE 字段及各节原始数据哈希；未执行客户端，未独立证明清理过程中所有代码和数据均保持行为一致，也未证明任一 EXE 是未经修改的官方发行文件。

后续引用 EXE 地址时必须同时记录归档哈希、映像基址、原始虚拟地址、函数范围、调用者与消费者、验证方式以及尚未证实的环节。不能只写地址而省略版本。

## 生成与检查

```text
python tools/version_manifest.py
python tools/version_manifest.py --check
```

生成命令会显式更新快照；`--check` 只比较，不修改清单或来源文件。NPK 在这一阶段只读取用于哈希计算，没有解包或复制。

## 明确授权的后续素材维护

2026-12-11 按用户确认从一个 NPK 中删除 `congcong.img`，维护代码放在独立 `$dnf-npk-maintenance` skill，原包备份在项目和客户端目录之外。[修改记录](npk-maintenance.md)和[逐条目版本数据](npk-maintenance.json)保留修改前后哈希；原始 999 项快照不覆盖。NPK 专项验证按照原快照加明确维护记录检查当前版本，原异常回归使用校验过的原包备份。

此后原始整个客户端快照的严格检查会同时报告已授权的 NPK 修改及原有 `minidump.dmp` 新增项；不将其表述为原始素材完全未变化。

开发迁移已改为使用 `dnf-client/regression/congcong.npk` 中按需重打包的原始异常 IMG，固定清单见 [npk-regression.json](../resources/npk-regression.json)，不依赖旧电脑的完整原包备份。NPK 专项核对可识别完整匹配原快照的安装及完整匹配维护记录的安装，分别要求各自的诊断集合；未知哈希或混合版本仍失败。历史维护备份和事务记录保留原位，未删除或改写。

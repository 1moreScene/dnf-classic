# 从原始 Citris-60 重建全部客户端资源

在新克隆的仓库根目录，用 Python 3.11 或更新版本运行一条命令。选择解压后的 Citris-60 1.1.0 原版，保留原始 NPK、两份 PVF、音乐、视频、字体、文本、audio.xml 和 Citris.dll。

```sh
python tools/rebuild_resources.py --client "/path/to/Citris-60"
```

也可传入包含 `Citris-60` 的上级目录。未传 `--client` 时读取 `CITRIS_CLIENT` 或 `config/sources.local.json`。默认输出到 `dnf-client/`。首次成功写入默认目录时会创建缺少的本机来源配置，已有配置保持不变。重建不需要 Cargo、旧电脑的资源目录或个人 skill。

若当前解释器缺少依赖，脚本优先使用仓库的 `.venv`，必要时创建它并通过 pip 安装[固定版本](../../requirements-resources.txt)。首次安装需可访问 Python 包源，离线时可预装依赖或用 `PIP_NO_INDEX=1` 和 `PIP_FIND_LINKS` 指向本地 wheel 目录。资源全部来自本地。

## 字体和退出状态

四份原版 TTF 从原客户端恢复。两份额外字体仅在本机查找，Git 只保存配置、长度和 SHA-256。可重复传 `--font-dir`，指定目录按参数顺序递归查找，即使文件改名也按内容匹配。自动搜索用户与系统字体目录以及用户 Downloads 顶层，限常见字体扩展名。已有目标中两份摘要正确的字体也能复用。加 `--no-system-fonts` 可禁用自动搜索。

```sh
python tools/rebuild_resources.py --client "E:/Games/Citris-60" --font-dir "E:/Fonts"
```

| 退出码 | 结果 | 后续处理 |
| --- | --- | --- |
| 0 | 所有资源已通过检查 | 可以编译和进行平台验证 |
| 1 | 资源版本、内容、目录或依赖不符合要求 | 根据错误检查原始安装、Git 输入和目标文件 |
| 2 | 仅缺额外字体，其他资源已写入 | 按末尾的路径和 SHA-256 准备相同字体，再次运行 |

`SimSun.ttc` 供桌面、iOS 和 OHOS 界面使用，缺失会影响启动。Android 的常规界面使用系统字体，当前共用的客户端打包检查同样需要宋体。

Windows、macOS、iOS、Android 和 OHOS 的战场共用 `Fonts/MSungPRC-Xbold.otf`。Windows 的对话、任务和触控标签也使用该字体。重建从 Git 恢复 UTF-8 中文词条 `native/warroom-zh.str`，按清单配方生成 `npc-dialog-font.json`，再按配置中的 SHA-256 匹配本机字体。发布时会核对这三份文件是否完整复制到暂存目录，不会附带其他本机 OTF。缺项时不下载字体，不选择近似版本。

## 重建范围

宽屏改过的 31 份通道 TIL 另有一份合并的原始通行表 `native/wide-gate-tiles.json`，随仓库提供，在编译时嵌入游戏。已有两份归档时运行 `.venv/bin/python tools/wide_gate_tiles.py` 可核对表内各行。需要从原档重新生成时加 `--write`。用途见[图外投射物](../pvf-script/monster-object-contact.md)。

[资源总表](rebuild/resources.tsv)按相对路径记录 1,844 份文件的来源、字节数和 SHA-256。仅 `ui-font.json` 按去掉额外字体 `source_path` 的标准格式计算，字体本身逐字节校验。生成目录约 2.53 GB，重跑时需为临时目录再预留一套资源的空间。

| 来源 | 文件数 | 重建方式 |
| --- | ---: | --- |
| git | 39 | 宽屏补图与定义、触控图片、中文覆盖表、已有决斗场图包和清单 |
| pvf | 2 | 从原版重放 940 份脚本的宽屏修改，频道归档按原字节保留 |
| packs | 1,323 | 根据[原包与目录序号](rebuild/packs/README.md)选择条目，重封 840 个图包、483 个音频包 |
| regression | 1 | 从原版单独选出异常 congcong.img，保留回归测试所需的原始正文 |
| files | 143 | [固定文件](rebuild/files/files.tsv)包括 95 首音乐、23 段视频、16 个文本、4 份字体、audio.xml 和 4 份从原生数据生成的文件 |
| manifest | 334 | 根据[清单配方](rebuild/manifests.json)恢复路径、排列、来源和脚本选择，按实际 NPK 与 PVF 计算目录和摘要 |
| font | 2 | 本机额外宋体与对话、战场共用字体 |

[宽屏重建](../../tools/rebuild_pvf.py)按已审查的[副本修订](../../tools/wide_audit/scene_changes.json)和[城镇修订](../../tools/wide_audit/town_changes.json)核对每处原文，共 899 MAP、36 TIL、3 DGN 和 2 ANI。写回后重读 140,175 个条目，检查路径、编号、变更范围、未变正文和整档摘要。禁止把宽屏成品作为原始输入。

| 归档 | SHA-256 |
| --- | --- |
| 原版 Script.pvf | `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230` |
| 宽屏 Script.pvf | `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697` |
| ChannelScript.pvf | `3528e1fa92dc5b79c2fe7f65ff063b69d3f88847cc938601f3135f84436ca606` |

清单的 68,971 条脚本记录中，67,246 条按原始 Script.pvf 读取，1,724 条按宽屏归档读取，另有一条记录频道归档。构建不复制旧 JSON。`ImagePacks2` 中的 841 个图包包含仓库已跟踪的决斗场图包。开发目录保留 63 个历史图包和 58 个历史音频包。[发行暂存](../../tools/package_desktop.py)按清单选出 778 个图包和 425 个音频包，按 [IMG 总表](client-img.tsv)检查 27,200 个不同外部路径及另行内嵌的宽屏补图。原版怪物全登记表中[已记录的 16 处缺失引用](../pvf-script/evidence/monster-missing-assets.tsv)未见于当前检查的地下城入口依赖，输出中会单独提示。

## 称号及聊天表情

重建同时恢复[额外称号、气球与聊天表情图集](client-img.md#称号气球与聊天表情)。`title-extra-resources.json` 的 `image_aliases` 保留「突破极限」的脚本拼写与原始 IMG 名映射。表情 30 只有声音，31 至 39 另有内容动画。`emoticon-audio.json` 从原版 `sounds_ui.npk` 选择 31 个 WAV，涵盖 10 个 RANDOM 及其所有子项。普通重建无需额外命令。

已有旧版开发资源时，可用 `python tools/title_resources_audit.py --build --check` 从已配置的来源单独补齐这三份清单和对应的增量包。该操作不改动 PVF 或已有图包。

## 怪物和 APC 的声音与台词

换机时仍只需运行本文开头的重建命令。[怪物和 APC 统一清单](rebuild/monster-apc.tsv)按相对路径记录原包、挂载包、完整声音分支和登记编号。表中优先列出原档缺项和待核实的触发条件。可以按“状态”筛选。

| 状态 | 如何处理 |
| --- | --- |
| 已补齐、已挂载 | 重建时自动恢复。部分声音复用其他包的 WAV，不能只复制新包。 |
| 原XML缺标签、原包缺文件 | 原始版本无可恢复的声明或样本。保留原始拼写和尾随空格，同一组其余分支仍须通过校验。 |
| 原表缺词、原档缺引用、原档缺 KEY | 记录词条、原始路径或登记编号。原档未提供的内容保留缺失状态。 |
| 原档缺概率、键未登记、未见候选、原档帧待核实、原档声明异常、待核实 | 台词、动作或事件条件的检查记录，见[逐项核对说明](../pvf-script/monster-audio.md)。 |

[音频包配方](rebuild/packs/SoundPacks.tsv)保留新增 19 个包的来源、目录序号与摘要，[清单配方](rebuild/manifests.json)恢复 `monster-apc-audio.json` 的 192 个声音根和依赖。重建末尾同时检查实际客户端加载的 JSON、各个 RANDOM 和 GROUP 的子项以及文件所在的包。缺一个可用分支也会报错。换机无需原电脑上的审计输出或编译产物。可在仓库根目录单独复查挂载关系。

```sh
python tools/monster_apc_resources.py --client dnf-client
```

## 空目录验收

指定全新的输出目录，重建完成后再独立比对。比对程序要求新报告目录，且报告不能位于被比较的目录内。

```sh
python tools/rebuild_resources.py --client "/path/to/Citris-60" --output artifacts/rebuilt-client
python tools/compare_resources.py --reference dnf-client --actual artifacts/rebuilt-client --report artifacts/resource-comparison
```

重建始终使用空白临时目录，先对照总表双向检查，再运行客户端依赖检查。目标已有的同名文件如与基线不符会停止，避免覆盖用户编辑的 PVF。目录中的个人设置和额外文件保留。发布工具会读取根目录全部 JSON，若发现总表外的旧清单，会提示改用空目录。独立比较仅排除根目录的 `DNF.cfg`、`DNF.cfg.lock`，其余文件均按实际大小写、长度、原始 SHA-256 检查。结果写入 `comparison.tsv` 和 `summary.json`。跨机比较时可加 `--allow-font-path` 放行仅有额外字体来源路径变化的配置，此差异仍在报告中单列。

本轮在 macOS 用同一份原始客户端和额外字体分别验证两种入口。首次指定空目录，第二次只带入仓库内的文件和待提交的新文件，在独立副本的 39 份 Git 资源上补入 1,805 份。两次生成的 1,844 份文件逐字节相同。另与开发目录比较，差异仅为 Finder 的 `.DS_Store` 与 `ui-font.json` 的本机字体来源路径。此检查覆盖资源构建和静态依赖，未覆盖各平台实机游玩。

## 维护配方

新增资源时先用已有采集工具形成项目目标文件，复核真实调用者。涉及图包时同步更新 [IMG 总表](client-img.md)。需要更换原始 NPK 选项、顶层 JSON 或验收基线时，先将相应结果采集到独立新位置。

```sh
python tools/rebuild_packs.py --client "/path/to/Citris-60" --capture-from dnf-client --output artifacts/new-packs
python tools/rebuild_manifests.py --client "/path/to/Citris-60" --capture-from dnf-client --output artifacts/new-manifests.json
```

复核选择顺序、脚本版本和路径后更新 `docs/resources/rebuild/packs/` 和 `manifests.json`。独立文件按 `files/files.tsv` 中的固定路径与摘要维护。随后用以下命令生成新的总表，复核变动并同步到 `docs/resources/rebuild/resources.tsv`。普通重建不会自动改写验收基线。

```sh
python tools/resource_inventory.py --capture-from dnf-client --output artifacts/new-resources.tsv
```

提交前再做一次空目录验收，检查 Git 变更里没有本机绝对路径、字体、个人配置或重建产物。

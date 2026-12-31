# 图像包和音频包的复现配方

`ImagePacks2.tsv` 和 `SoundPacks.tsv` 分别记录这两个目录中需要从原版 Citris-60 重建的 NPK，包含开发工作区保留的历史包。发布时仍按客户端资源清单选择包。Git 已跟踪的 `ImagePacks2/pvp_90cn.npk` 由完整资源重建流程单独处理。

每行记录一个输出包。第一列是文件名，第二列是整个输出文件的 SHA-256。第三列是 JSON 数组，每项为一个原包名及从零开始的原目录序号列表。外层数组与序号列表都保持输出顺序。原包的长度和 SHA-256 取自 [Citris 60 版本记录](../../../versions/citris60-1.1.0.json)。配方不存放素材正文。

重建时，脚本先用仓库的 `raw-exe/DNF.exe` 取得文件名表并验证来源摘要。维护工具沿用首段来源的 32 字节区域，保留各条目的原始编码名称与正文，重新计算偏移后回读，再核对输出包摘要。原版 Tutorial02 和 TowersStoryImage 的最后一个条目之后有站点标记，工具只在原包摘要与标记内容均符合记录时略过该尾缀。

## 单独核对 NPK

从仓库根目录执行，使用原始安装目录和新的输出目录。已存在的同名包不会被覆盖。

```sh
python tools/rebuild_packs.py --client "/path/to/Citris-60" --output artifacts/rebuilt-client
python tests/test_rebuild_packs.py
```

## 更新配方

只有在工作区素材包调整后才需要重新采集。请将新清单输出到单独目录，对照本目录复核新增、删除和选择顺序的变化。

```sh
python tools/rebuild_packs.py --client "/path/to/Citris-60" --capture-from dnf-client --output artifacts/new-pack-recipes
```

采集按原始编码名称和正文摘要匹配条目。若有多个完全相同的候选，首项还要匹配保留区，其余项优先沿用上一项的来源包，再取按文件名和目录序号排序的首个候选。此时配方记录能逐字节复现输出的来源，不推断当时实际选用了哪份相同副本。

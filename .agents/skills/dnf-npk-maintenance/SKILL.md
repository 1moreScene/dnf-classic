---
name: dnf-npk-maintenance
description: "维护本地 Citris 60 NPK：选择 IMG 重打包、删除归档条目、备份及恢复，并核对保留正文。用于离线素材维护，不用于游戏运行时解析。"
---

# Citris 60 NPK 维护

将重打包放在此 skill 的 Python 脚本中。项目 Rust 运行时只保留读取器，不为素材维护加入写入器、文件名特判或异常格式兼容。

使用前读 [references/format.md](references/format.md)，核对 EXE 哈希与来源目录。辅助脚本只支持已核实的连续条目布局、32 字节不解释区域及不超过 256 MiB 的单个 NPK；不支持的布局直接停止。只使用用户磁盘上的 Citris-60 素材，不搜索外部实现。

## 选择条目重打包

用 `scripts/npk_maintenance.py --exe EXE inspect SOURCE` 查看原目录、正文哈希及 NPK 哈希。

用 `repack SOURCE OUTPUT --include VIRTUAL_PATH --expect-sha256 HASH` 选出需要的条目；也可用 `--exclude VIRTUAL_PATH` 排除条目。选项可重复，二者互斥。新输出禁止覆盖现有文件。保持原条目顺序、编码后的文件名字节和不解释区域，正文不解码、不修改。

## 修改来源 NPK

删除源条目前，核对具体来源包与条目，检查 PVF 引用并告知实际发现；不把引用存在等同为运行时一定可达，也不把用户的“可能无用”当作无引用证据。

用户明确要求修改来源时执行修改；会话中已经给出的确认持续有效，不重复询问。单独请求提取或重打包不授权覆盖源包。

```text
python scripts/npk_maintenance.py --exe EXE remove SOURCE --entry VIRTUAL_PATH --expect-sha256 HASH --client-root CLIENT --backup-dir BACKUP --receipt RECEIPT --project-root PROJECT
python scripts/npk_maintenance.py --exe EXE verify RECEIPT
```

备份目录必须在客户端目录和项目目录之外，不把整个来源 NPK 复制进项目。脚本先验证保留条目的全部字节、创建可核对备份与准备记录，最后在源包所在文件系统原子替换；摘要不一致、选项歧义、已有输出或其他错误时停止，不自动重试或扩大删除范围。

保留原版本快照，另记录明确的修改前后哈希、移除条目及保留条目哈希。项目验证应区分当前素材和经过哈希核对的原始备份：当前包须确认条目消失，原异常的回归测试仍可读取备份，不能删除测试或改解析规则使异常通过。PVF 的引用变化属于额外编辑，不随 IMG 删除自动修改。

只有用户要求撤销时才执行 `restore RECEIPT --expect-sha256 CURRENT_HASH`；它要求当前包仍匹配修改后哈希，恢复后保留备份与记录。

## 验证

执行 `python -m unittest discover -s scripts -p test_npk_maintenance.py -v`。对实际操作，再以独立 Python 目录检查和项目只读 Rust 工具核对新包、移除项及保留正文。数据检查不等同于原客户端运行验证。

# 客户端 agetype 与 CHANNELINFO

`raw-exe/DNF.exe` 的 43FB80 写入 `[108BDD8]+15C`，日志 D19644 为 `agetype set %d`。下文地址为基址 400000 的十六进制 VA，启动器的文件偏移另行标注。

| 本地证据 | SHA-256 |
| --- | --- |
| DNF.exe | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| Script.pvf，50325 | `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230` |
| Citris60-1.1.0-full 下的 AradLauncher.exe | `db8d7d3c1828a76a76a08d2cef3fd986b86e6da76912f828bcec1c2faaa1a790` |

## 启动和连接频道

1. 40C94F 将 agetype 初始化为 2。DebugConfig.txt 的 `[age]` 在 409C07..409C2B 直接传给 43FB80，参数已经是分级。
2. 本地 AradLauncher.exe 在文件偏移 BC5324 内嵌 launch_citris。内嵌程序的 402123、402137 用 VA 415518（外层文件偏移 BD923C）的格式串生成启动命令，40217B 调用 CreateProcessW。可执行文件名之后的字段以问号分隔，共 15 项，第八项为常数 20。
3. 客户端在 40DAF4 写入 108BDD8，40DB1E 调用 401AD0 拆分问号字段。40DC19 从 `[+18C]+1C` 取第八项，经 B30C10、C5BC83 转为整数存入 +150，40DD20 附近的日志为 `userAge_ %d`。40DDD0 取第四项作为用户 ID。B0E733 将年龄传入 CNEntranceChannel 的 +100。B0D6BD 附近的旧式字符串列表只有在该年龄为 −1 时才采用服务端年龄。B0DAED..B0DB68 的二进制频道列表首项为服务器个数。对应 `references/Citris60-Server/src/Citris60.Server/Proto/Core/CitrisCompat.cs` 的 BuildHf2009ServerGroups 和 `crates/protocol/src/channel.rs` 的 parse_groups。
4. B0BB50..B0BDDF 在连接前按年龄、账号和大区设置分级。423620 处理 CHANNELINFO，423890..4238CA 将大区号、频道号分别写入 10873C0、10873C8。对应 `references/Citris60-Server/src/Citris60.Server/Net/ChannelCodec.cs` 的 BuildCitris2009ChannelInit 和 Rust 的 ChannelInfo。423A7D..423B41 按回包重新确定分级。

## 分级规则和资源

423A7D 通过 4392A0 和 C5C239 将账号转为小写。4048D0 精确匹配 `testman111`、`dnftest248`、`dnftest249`、`dnftest250` 任一个时选 2。441320 → 919440 → 421300 用大区号 10873C0 在 `108CB68+1C` 的树中查询，命中也选 2。919FA7..91A009、91B540 从 `etc/serverparameter.etc` 的 `[light server no]` 到 `[/light server no]` 逐个写入整数键，当前脚本第 430..432 行仅有 8。

其余情况由 438F70 读取 CNEntranceChannel 的 +100，43FE20 对年龄作有符号比较。423B46..423B70 调用 BC92A0 更新 128D380 中的两字符资源变体，空串清除之前的选择。

| 年龄 | agetype | 资源变体 |
| --- | --- | --- |
| 小于 15 | 2 | TN |
| 15 至 17 | 0 | 18 |
| 至少 18 | 1 | 空串 |

`dnf_pvf::channel::light_servers` 读取当前脚本。游戏层的 `AgeType::for_channel` 接收年龄、账号、大区号和脚本集合，`suffix` 公开对应的资源变体。客户端 Assets 启动时取 2，在收到 Connected 时使用本地启动器的 20 和频道数据重算。普通账号在默认大区 0 取 1。ActorView::prepare 将本机分级传入本地角色、队员和 APC。当前实现针对本地启动器和二进制频道协议，没有新增其他启动器参数、DebugConfig.txt 入口或旧频道列表协议。

[暗天波动眼 20058](../pvf-script/wave-eye.md) 在 64A79B 直接比较 agetype 和 2。创建包不传分级，两端各自选择画面。该处只对 2 使用 TN，0 与 1 共用普通和 Horror 两套动画。

## 验证范围

运行 `.venv/Scripts/python tests/test_wave_eye.py`。只读核对本地启动器的哈希、格式串引用和第八项。隔离执行原指令 423A7D..423B75 与 64A79B..64A7E5，替换日志、UI、受保护整数读取和随机数入口，记录真实分支的分级、资源变体、ANI 路径和随机调用次数。Rust 读取实际 PVF，覆盖切换大区、混合大小写账号、接收端与创建端分级不同，以及左右朝向的离屏绘制。未运行原版启动器或连接线上服务。

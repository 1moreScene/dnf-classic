# Rust NPK / IMG 读取器

`dnf-npk` 根据[固定 EXE 调研](npk-img.md)实现只读 NPK 目录访问和 IMG 版本 1/2 解析，运行时代码及 zlib 后端均为 Rust。命令行程序为 `npk-tool`，Python 负责独立验证。素材仍来自本机 Citris-60，没有将 NPK 复制进项目。

## 已实现范围

| 内容 | 行为 |
| --- | --- |
| NPK 目录 | 校验标识、数量、264 字节记录、名称终止符及每个条目范围 |
| 名称解码 | 使用 EXE 低字节异或表；保留解码后的原始名称字节，并严格以 CP949 转为文本 |
| 路径查询 | 斜杠与 ASCII 大小写规范化；同一个包中后插入的同名记录覆盖之前记录 |
| 正文读取 | 通过 `Read + Seek` 按需读取单个条目，不常驻整个 NPK |
| IMG 版本 1 | 帧头与正文交错布局 |
| IMG 版本 2 | 独立索引与集中正文布局，计算逐帧正文偏移 |
| 磁盘颜色 | `14` / `15` / `16`，分别为 2 / 2 / 4 字节每像素 |
| 压缩编号 1 | 20 字节帧头；16 位输入正文含 8 字节坐标前缀；按尺寸直接读取原始像素，详见[专项证据](img-compression-1.md) |
| 压缩编号 5 | 按有效宽高及像素字节数读取正文；不使用声明长度修复偏移 |
| 压缩编号 6 | 严格 zlib 解压，验证精确输出长度、流结束及全部输入消耗 |
| 引用帧 17 | 引用之前的帧，迭代建立已解析根索引，不递归解码或复制引用正文 |
| 空帧 | 仅按 EXE 确认的条件跳过像素正文，允许相应版本 2 空帧正文被省略 |
| 像素接口 | 返回原始磁盘颜色格式的像素字节；空帧返回 `None` |

CP949 是读取器的明确文字解码选择，不把它称为已证实的 EXE 代码页。原名称字节保存在 `Entry::name_bytes` 中；非 ASCII 的区域设置大小写规则及多个 NPK 的实际挂载顺序尚未调研完整，没有推测性实现。

IMG 原始帧字段保存于 `raw_fields`，编号 1 为五字段短头，编号 5/6 为九字段帧头；Rust 使用 `FrameFields` 枚举保留两种实际布局。编号 1 的 16 位输入另保留正文中的 `payload_coordinates`。有效几何按客户端存储规则解释：画布宽高取无符号低 16 位，裁剪坐标取有符号低 16 位。编号 5/6 的宽高也取低 16 位；编号 1 对高 16 位非零的宽高明确拒绝，因为索引与完整流读取存在不同的尺寸使用方式。原字段高位仍保留。

`Image::parse` 检查全部元数据及正文边界，`decode_frame` 才验证指定非空帧的实际像素流。因此只成功解析元数据不表示所有压缩正文均通过解压检查。

编号 3 和其他未知编号、向尚未出现帧的引用、自引用及越界输入都明确报错。编号 1 的颜色 16 布局由客户端 CND3DTexture4444 + 输入位 `0x10` 路径证实；普通 CND3DTexture32 的索引路径会报告不支持，后续渲染器须保留该前提。没有实现 GPU 上传、通道转换、画布合成或最终渲染。

编号 1 的 `empty` 始终为 `false`：其索引初始坐标不允许跳过正文。正文坐标在加载后才可能满足最终绘制的空帧条件，这不允许省略或跳过真实像素。`stored_pixels` 返回包含坐标前缀的完整存储正文，`decode_frame` 去除坐标前缀后返回纯像素。

## Rust 接口

源码见 [NPK 读取器](../../crates/npk/src/archive.rs)、[IMG 解析器](../../crates/npk/src/img.rs)。

```rust
use dnf_npk::{Archive, img::Image};

// 只打开 NPK 并读取目录。
let mut archive = Archive::open("sprite.NPK")?;
let bytes = archive.read("sprite/login.img")?;
let image = Image::parse(&bytes)?;

// 引用帧共享根帧的读取规则，空帧不访问正文。
if let Some(pixels) = image.decode_frame(0)? {
    // pixels 为原始颜色格式字节，不是已转换的 RGBA 图像。
}
```

`Archive::new(reader, key, limits)` 接受任意 `Read + Seek` 读取器和显式名称密钥；`Image::with_limits` 接受同一组可配置资源上限。默认值：NPK 条目数量 1,000,000、单条目 256 MiB、IMG 帧数 1,000,000、单帧解压像素 64 MiB。所有正文读取、尺寸乘法及解压分配都检查范围或溢出。

IMG 借用输入字节，调用方须在使用图像期间保留条目缓冲区。帧列表只读，不能通过修改已解析的引用编号破坏解析器不变量。

## 命令行

以下 `PACK`、`CLIENT_DIRECTORY` 需替换为实际路径，`OUT` 的上级目录需存在。

```text
cargo run -p dnf-tools --bin npk-tool -- info PACK
cargo run -p dnf-tools --bin npk-tool -- list PACK sprite/
cargo run -p dnf-tools --bin npk-tool -- img PACK sprite/login.img
cargo run -p dnf-tools --bin npk-tool -- frame PACK sprite/login.img 0
cargo run -p dnf-tools --bin npk-tool -- pixels PACK sprite/login.img 0 OUT
cargo run -p dnf-tools --bin npk-tool -- extract PACK sprite/login.img OUT
cargo run -p dnf-tools --bin npk-tool -- scan CLIENT_DIRECTORY
```

`extract` 输出精确条目字节，`pixels` 输出非空帧解压后的原始像素。输出文件均以 `create_new` 创建，禁止覆盖已有文件；虚拟路径不自动拼接为输出磁盘路径。空帧的 `frame` 输出 `empty: true`、像素长度和哈希为 `null`，`pixels` 则明确失败。

`scan` 检查所有 NPK 目录和全部条目正文，输出完整 JSON 后，只要有任何解析或解压诊断就返回 `1`。当前本地来源已按用户确认移除 `congcong.img`，扫描应无诊断并返回 `0`；原始安装中的错误仍须精确重现。扫描使用路径排序仅为结果可重复，不作为客户端加载优先级。专项验证识别原始安装和已记录的维护版本，两种版本必须精确匹配对应全部 NPK 哈希及诊断集合，不自动维护新电脑安装的源包。

### congcong.img

原始版本中该条目在普通像素帧第 38 帧（从零编号）失败：

```text
frame 38: non-empty pixel data exceeds entry
```

解析器没有针对文件名、声明长度异常或 zlib 特征切换读取规则。对经过哈希核对的原包备份，`img`、`frame`、`pixels` 对该 IMG 仍返回同一错误；当前源包中的该条目已明确删除，查询返回不存在。重打包在独立 skill 中执行，原包和其余 11 个条目均有核对记录，见[素材维护版本记录](../versions/npk-maintenance.md)。原异常的原因和 EXE 证据见[来源矛盾](npk-img.md#全量扫描与未解决的来源矛盾)。

换机开发使用 `dnf-client/regression/congcong.npk`，仅含从已核对原始包选出的异常 IMG；测试核对 [npk-regression.json](npk-regression.json) 中的包和正文哈希，仍要求第 38 帧失败。原始 IMG 正文未修改，只重建 NPK 目录偏移，不依赖旧电脑的完整原包备份或本机维护配置。回归包不在游戏运行时素材清单内。生成命令为 `python tools/npk_regression.py`，已维护的安装须通过 `--source 原始包路径` 提供原始输入。

## Python 自动化验证

```text
.venv\Scripts\python -X utf8 tools/verify_npk_img.py
```

Linux / macOS 使用 `.venv/bin/python`。脚本执行格式检查、Clippy、构建、编号 1 专项 EXE 证据及受限指令检查、25 项 NPK/IMG 测试，以及全量 Rust / Python 独立比对；本机已安装的两个 macOS 目标另外执行编译检查。Cargo 以 `--locked --offline` 运行，需要先完成依赖下载。通用解压依赖来自本机 Cargo 缓存，没有搜索外部 NPK / IMG 实现。

全量比较包含：

1. 所有 NPK 的长度、完整 SHA-256，并对照原版本快照，禁止自动更新基准。
2. 每个目录记录的索引、偏移、长度、原名称字节，以及每个正文的 SHA-256。
3. 每个成功 IMG 的原始 32 字节头、全部帧记录、正文偏移、长度、引用根索引和空帧判定。
4. 每个 NPK 每种版本 / 颜色 / 压缩组合的一个优先非空样本，分别比较存储正文和解压像素的 SHA-256；空帧样本明确标记，不伪造像素。
5. 当前来源的全部诊断集合精确一致，并按明确版本记录检查；维护后集合应为空，原始安装则保留已记录的 `congcong.img` 诊断。原始异常另外从校验过的按需重打包回归素材读取，仍必须在第 38 帧报错。新增诊断、未记录的素材变更或错误返回成功都会使验证失败。

规范摘要均采用 SHA-256，小端整数：条目摘要依次加入 `u32(index, offset, length, name_bytes_length)`、名称原字节及正文 SHA-256；单个 IMG 摘要加入原头和各帧原索引记录（20 / 36 / 8 字节），存在编号 1 的正文坐标时再加入其两个原始 `u32`，然后加入 `u64(body_offset, stored_bytes)`、`u32(resolved_index)`、`u8(empty)`。包内 IMG 摘要依次加入成功 IMG 的 `u32(entry_index)` 和其摘要。摘要覆盖全部字段，避免只比较帧数而漏掉偏移或引用差异。

验证报告为 `artifacts/npk-img-verification.json`，两份完整比对输入分别保存在 `artifacts/npk-img-rust-scan.json` 和 `artifacts/npk-img-python-scan.json`。验证脚本返回 `0` 表示当前来源检查通过，且原始异常的备份回归也通过；维护后的源目录 `scan` 返回 `0`，原始异常备份的解析仍保持失败。

全量检查覆盖全部帧元数据，像素解压使用上述分层样本及构造的损坏流，不表示对全部来源帧逐一完成像素解压，也不表示实际 macOS 运行或 GPU 渲染已经验证。

## 2026-12-11 实测结果

| 检查项 | 结果 |
| --- | --- |
| Windows x86_64 格式、Clippy、构建 | 通过 |
| Python 测试 | 25 项通过，无跳过 |
| 编号 1 EXE 指令检查 | 两种纹理类的 6 组标志状态通过；GPU 调用为明确替代，不是原客户端执行 |
| 来源中的编号 1 帧 | 0；该分支通过原指令、受限解释与构造数据验证 |
| NPK 完整哈希与声明版本 | 748 个与原快照一致，1 个匹配明确的维护版本记录 |
| 所有条目正文及目录摘要 | 99,381 个，Rust / Python 一致 |
| IMG 总数 / 完整解析数 | 93,747 / 93,747 |
| 成功解析的全部帧元数据 | 16,125,268 条，字段及派生偏移摘要一致 |
| 逐包格式样本 | 1,467 个，其中 1,302 个非空样本独立解压及哈希一致，165 个明确标为空帧 |
| 空帧正文省略说明 | 7 个 IMG，两种实现一致 |
| 当前来源诊断 | 0；原备份中的 `congcong.img` 第 38 帧越界另作回归 |
| `aarch64-apple-darwin` | 编译检查通过，未在 macOS 执行 |
| `x86_64-apple-darwin` | 编译检查通过，未在 macOS 执行 |

维护后验证脚本及内部 Rust 全量 `scan` 的真实退出码均为 `0`。原始调查数据不覆盖；当前版本以原快照加明确维护记录为准。严格原始客户端清单仍报告本次 NPK 修改和原有 `minidump.dmp` 差异。

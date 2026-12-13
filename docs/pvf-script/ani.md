# Citris 60 二进制 ANI

实现位置：`crates/pvf/src/ani.rs`。本阶段实现结构读取、原始字段保留和重编码校验，未接入动画播放、IMG 渲染、声音播放或命中结算。

## 本地证据及版本

- 来源 EXE：`raw-exe/DNF.exe`，SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`，映像基址 `0x00400000`。该文件的静态清理来源限制仍适用，详见版本清单。
- 来源 PVF：固定清单中的客户端 `Script.pvf`，SHA-256 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。
- 保存的原始指令、范围哈希、分支表和 UTF-16 标签字符串：[ani-exe.json](evidence/ani-exe.json)、[ani-exe.txt](evidence/ani-exe.txt)。文档中的布局均按本地 EXE 逐项复核；不使用其他版本的解析器作为行为依据。

| 证据范围 | 观察到的读取或赋值 |
| --- | --- |
| `0x00ADE0FE–0x00ADE164` | 根据 `0x00899460` 的返回值分别调用二进制读取函数 `0x00ADB420` 或文本读取函数 `0x00ADC210` |
| `0x00ADB579–0x00ADB612` | 经 `0x0089AB20` 获取文件字节；依次读取帧数、路径数量和路径长度前缀；路径指针表容量 255 |
| `0x00ADB612–0x00ADB719` | 全局参数分派与读取，分支表位于 `0x00ADC184`，选择表位于 `0x00ADC198` |
| `0x00ADB730–0x00ADB924` | 每帧调用 `0x00AE0AA0` 初始化；读取帧前碰撞框，六个 i32 送入公共容器，按编号存入不同集合 |
| `0x00ADB92A–0x00ADB9DE` | 图像路径索引；`-1` 分支不读取图像帧编号，其余分支再读取一个 i16 |
| `0x00ADBEAA–0x00ADBED8` | 两个 i32 图像位置和帧参数数量 |
| `0x00ADBED2–0x00ADC140` | 帧参数载荷，分支表位于 `0x00ADC1AC`，选择表位于 `0x00ADC1EC` |
| `0x00ADC2B4–0x00ADCA07` | 文本标签表初始化，包括共用字符串地址 `0x00E9115C` 的 `[FLIP TYPE]` |
| `0x00ADCBDA–0x00ADDA60` | 文本分支对同一帧字段赋值，用于交叉核对二进制编号与原始标签名称 |
| `0x00AE0AA0–0x00AE0B7B` | 帧数据初始化；不在结构解析结果中补造缺省参数记录 |

静态证据到此只覆盖格式选择、输入字节、字段读取、帧初始化和字段写入。没有执行客户端，也未完整验证动画生命周期、实际绘制、碰撞消费者或联机同步链；不能将结构读取结果称为这些运行时机制已经实现。

## 文件结构

所有整数均为小端。数量字段使用 EXE 的有符号 i16；安全读取器拒绝负数和越界，不复现原函数的无边界内存读取。

| 顺序 | 内容 |
| --- | --- |
| 1 | 帧数 i16 |
| 2 | 图像路径数量 i16，随后逐条为长度 i32 与对应字节 |
| 3 | 全局参数数量 i16，随后逐条为编号 i16 与对应载荷 |
| 4 | 按帧数重复下表中的帧结构 |

| 帧内顺序 | 内容 |
| --- | --- |
| 1 | 碰撞框记录数 i16，随后为 `0x0E` 或 `0x0F` 与六个 i32 |
| 2 | 图像路径表索引 i16；为 `-1` 时无图像，否则必须指向路径表 |
| 3 | 仅在图像索引不为 `-1` 时存在的图像帧编号 i16 |
| 4 | 图像位置两个 i32 |
| 5 | 帧参数数量 i16，随后逐条为编号 i16 与对应载荷 |

路径和声音字符串保留全部原始字节，并提供严格 CP949 显示文本；无法严格解码时显示文本为 null，原始字节仍可完整重编码。浮点参数保存 u32 位模式，包括负零和 NaN，不经过十进制文本往返。调用方可用 `f32::from_bits` 解释位模式。

参数列表保留原顺序和重复记录。结构中的 `offset` 均为**解密后 ANI 原始字节偏移**，不同于文本词法清单使用的解码后 UTF-8 偏移。

## 参数编号与载荷

全局区段只允许 `0x00`、`0x01`、`0x03`、`0x12`；碰撞框区段只允许 `0x0E`、`0x0F`；其余表内参数用于帧参数区段，其中 `0x01` 也可出现在帧参数区段。

| 编号 | EXE 中的原始标签 | 载荷 |
| --- | --- | --- |
| `0x00` | `[LOOP]` | u8 |
| `0x01` | `[SHADOW]` | u8 |
| `0x03` | `[COORD]` | 文件中占两字节；目标函数只使用低字节，结构保留全部 i16 |
| `0x07` | `[IMAGE RATE]` | 两个 f32 位模式 |
| `0x08` | `[IMAGE ROTATE]` | 一个 f32 位模式 |
| `0x09` | `[RGBA]` | 四个 u8，保持顺序 |
| `0x0A` | `[INTERPOLATION]` | u8 |
| `0x0B` | `[GRAPHIC EFFECT]` | i16；仅值为 5 时额外读取三个 u8；值为 6 时目标 EXE 的读取函数返回失败 |
| `0x0C` | `[DELAY]` | i32 |
| `0x0D` | `[DAMAGE TYPE]` | i16 |
| `0x0E` | `[DAMAGE BOX]` | 六个 i32 |
| `0x0F` | `[ATTACK BOX]` | 六个 i32 |
| `0x10` | `[PLAY SOUND]` | 长度 i32 与字符串原始字节 |
| `0x11` | `[PRELOAD]` | 无载荷 |
| `0x12` | `[SPECTRUM]` | u8、两个 i32、四个 u8、i16，共 15 字节；两个 i32 按原顺序保留，未推断时间参数含义 |
| `0x17` | `[SET FLAG]` | 文件中占四字节；读取函数仅取低 i16 写入帧偏移 `+0x76`，然后跳过四字节；结构保留全部四字节 |
| `0x18` | `[FLIP TYPE]` | i16，写入帧偏移 `+0x54`；文本分支将 `HORIZON`、`VERTICAL`、`ALL` 写入同一字段 |
| `0x19` | `[LOOP START]` | 无载荷 |
| `0x1A` | `[LOOP END]` | i16 |
| `0x1B` | `[CLIP]` | 四个 i16 |

这张表记录存储布局及已核对的字段赋值，不等同于参数运行时效果的完整语义文档。未知编号、错误区段、越界索引、截断或末尾剩余数据均产生明确错误，不根据资源路径添加特判。

## 全量结果和未解决条目

本次共有 78,692 个二进制 `.ani`：78,589 个完整解析，得到 394,403 帧；每个已解析条目的结构重编码与原始解密字节完全一致。独立 Python 解析的全部结构摘要、参数次数、涉及文件数及诊断路径集合均与 Rust 一致。

另外 103 个条目保留格式诊断，完整路径、原始条目 SHA-256 和错误位置见 [inventory.json](generated/inventory.json) 的 `binary_ani.errors`。例如：

- `passiveobject/character/gunner/animation/veiledcut/fastknee2.ani` 使用图形效果值 6，目标 EXE 的 `0x00ADBF73–0x00ADBFE2` 分支明确返回失败。
- `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/animation/start_pointmark.ani` 在按目标布局读取后剩余两字节，其末尾 `[LOOP END]` 数据宽度与目标读取分支不同。未自动改用四字节载荷。
- `equipment/character/common/title/titleanimation/welcome_of_seria.ani` 的路径数量字段为零，后续却包含路径数据，目标布局无法形成有效记录。未修正数量后冒充原始读取结果。

这些静态诊断不能推导出“官方运行时必然拒绝全部 103 个条目”：原函数不实施同样严格的边界及结束位置检查。除明确返回失败的分支外，运行时表现仍待验证；也尚未确定这些文件为何采用不同布局。

不引入其他版本兼容解析，不自动修改客户端素材。22 个文本 ANI 及 13 个空 ANI 仍按原有内容分类记录，不计入二进制 ANI 数量。

## 命令和验证

```text
cargo run -p dnf-tools --bin pvf-tool -- ani PATH_TO_SCRIPT_PVF character/swordman/animation/stay.ani
cargo run -p dnf-tools --bin pvf-tool -- ani-verify PATH_TO_SCRIPT_PVF
```

`ani` 输出一个文件的完整结构。`ani-verify` 扫描全部二进制 ANI、执行重编码校验，输出所有统计和错误；存在上述诊断时退出码为 1。`inventory` 作为清单生成命令会成功保存诊断，并分别标为 `binary_ani_parsed` 与 `binary_ani_error`，不将后者计为已支持。

Python 构造归档测试覆盖全部已实现编号和载荷、每个字节位置的截断、缺失图像帧字段、条件颜色参数、重复标签、非有限浮点位、负数数量、错误区段、错误索引和未知编号。证据检查另行核对 EXE 整体哈希、各范围哈希、分支表和所有原始标签字符串。

重现本地静态证据：

```text
python tools/exe_disasm.py --range 0xADB420:0xADC181 --range 0xADE0FE:0xADE165 --range 0xAE0AA0:0xAE0C9A --range 0xADC2B4:0xADCA08 --range 0xADCBDA:0xADDA64 --ani-tables --output artifacts/ani-exe.json
```

Capstone 只用于 Python 静态证据工具，不进入 Rust 运行时。以上所有操作只读取原始 EXE 和资源。

活动角色的公共受击消费者现读取当前 ANI 帧编号 `0x0D` 的 `[DAMAGE TYPE]`，不再忽略已解析的类别。其普通本体、控制端扣血与霸体响应的使用边界见[公共命中接收](../resources/character-hit-receive.md)；本轮未接复合主体或运行时类别覆盖。


## UI 视觉消费者

`dnf_client::animation` 读取这里的结构解析结果，提供 UI 用毫秒时间轴、实例暂停/定位、帧延迟、全局循环、局部重复、RGBA/位置插值和图像变换。证据区间、方法表和实际范围见 [控件消费者证据](evidence/ui-controls-exe.json) 与 [用法](../resources/ui-controls.md)。局部 `[LOOP END]` 的 i16 是重复次数，起点由对应 `[LOOP START]` 保存，不能把重复次数误作帧号。图像转换和纯软件混合已经独立验证；原 D3D/GDI 像素等价、音频设备、游戏碰撞和对象生命周期没有由 UI 测试替代验收。

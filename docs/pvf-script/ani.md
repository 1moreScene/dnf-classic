# Citris 60 二进制与文本 ANI

严格入口检查声明的结构和尾部。播放入口按有符号数量处理帧与碰撞框参数，保留越界索引和截断错误。参见[播放读取与源码地址](passive-playback.md)。

`crates/pvf/src/ani.rs` 的 `Animation::parse` 统一读取二进制和文本 ANI。文本分支位于 `crates/pvf/src/ani/text.rs`。两种格式共用帧、参数与碰撞框结构，二进制提供逐字节重编码。[被动对象与客户端播放](passive-receiver.md)使用 `Animation::parse_for_playback`。两者共用二进制字段读取和文本解析，播放入口按原版在最后一帧结束时返回。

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
| `0x00ADC210–0x00ADCA07` | 初始化文本读取器和 23 个标签，包括共用字符串地址 `0x00E9115C` 的 `[FLIP TYPE]` |
| `0x00ADCA08–0x00ADCBD9` | 区分 `[FRAME MAX]` 和帧起始标志，按声明次序选择或追加帧，调用 `0x00AE0AA0` 初始化 |
| `0x00AE2340`、`0x00AE2060` | `[FRAME MAX]` 调整帧容器大小，扩展时追加初始帧，缩小时删除末尾帧 |
| `0x00AD68B0–0x00AD6904` | 启用时分配 SPECTRUM 对象，传入零直接返回，保留已有指针 |
| `0x00ADCBDA–0x00ADDA60` | 文本分支对同一帧字段赋值，用于交叉核对二进制编号与原始标签名称 |
| `0x00AE0AA0–0x00AE0B7B` | 帧数据初始化；不在结构解析结果中补造缺省参数记录 |

REA 对上述 EXE 读取了 `0x00ADDA64` 的 23 项直接跳转表（`ev_0fe563e61535d7da3655befb51e5603212dc4f6332d5880519ddf158c5755a23`）和 `0x00ADC015` 的声音读取分支（`ev_77f36568a840355fdad08283129172a343b251d6308bd1569166483bce2fc1f5`）。可用下方脚本从本地 EXE 独立重建。静态证据只覆盖输入、分派、字段读写和容器操作。另有隔离 x86 指令测试，未启动原客户端。

## 二进制文件结构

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

路径表按完整声明长度推进。图像路径与声音共用 `0x104` 字节缓冲区，最多复制 259 字节并补零。显示文本在首个零字节结束，严格 CP949 解码失败时为 null。路径为空时 `0x00ADBCE9` 跳过图像查找，仍保留原始路径索引和帧号。

`[PLAY SOUND]` 在 `0x00ADC015–0x00ADC060` 按截到 259 的长度推进游标。长度为零时跳过赋值，保留同帧上一次声音。结构保留实际读取的字节，发生截短时另存原长度前缀 `declared_length`，保证重编码一致。浮点参数保存 u32 位模式，包括负零和 NaN，调用方可用 `f32::from_bits` 解释。

参数列表保留原顺序和重复记录。结构中的 `offset` 均为**解密后 ANI 原始字节偏移**，不同于文本词法清单使用的解码后 UTF-8 偏移。

## 参数编号与载荷

全局区段只允许 `0x00`、`0x01`、`0x03`、`0x12`；碰撞框区段只允许 `0x0E`、`0x0F`；其余表内参数用于帧参数区段，其中 `0x01` 也可出现在帧参数区段。

| 编号 | EXE 中的原始标签 | 载荷 |
| --- | --- | --- |
| `0x00` | `[LOOP]` | u8 |
| `0x01` | `[SHADOW]` | u8。全局默认开启，帧内 FF 保持当前实例状态，见[角色投影](../resources/options.md#角色阴影和地面倒影)。 |
| `0x03` | `[COORD]` | 文件中占两字节；目标函数只使用低字节，结构保留全部 i16。投影时低字节为 1 以 IMG 裁剪矩形中心为枢轴。 |
| `0x07` | `[IMAGE RATE]` | 两个 f32 位模式 |
| `0x08` | `[IMAGE ROTATE]` | 一个 f32 位模式 |
| `0x09` | `[RGBA]` | 四个 u8，保持顺序 |
| `0x0A` | `[INTERPOLATION]` | u8 |
| `0x0B` | `[GRAPHIC EFFECT]` | i16；仅值为 5 时额外读取三个 u8；值为 6 时目标 EXE 的读取函数返回失败 |
| `0x0C` | `[DELAY]` | i32 |
| `0x0D` | `[DAMAGE TYPE]` | i16 |
| `0x0E` | `[DAMAGE BOX]` | 六个 i32 |
| `0x0F` | `[ATTACK BOX]` | 六个 i32 |
| `0x10` | `[PLAY SOUND]` | 长度 i32 与最多 259 个原始字节 |
| `0x11` | `[PRELOAD]` | 无载荷 |
| `0x12` | `[SPECTRUM]` | u8、两个 i32、四个 u8、i16，共 15 字节。两个整数分别写到对象 `+8`、`+4`，与文本 TERM、LIFE TIME 顺序相同 |
| `0x17` | `[SET FLAG]` | 文件中占四字节；读取函数仅取低 i16 写入帧偏移 `+0x76`，然后跳过四字节；结构保留全部四字节 |
| `0x18` | `[FLIP TYPE]` | i16，写入帧偏移 `+0x54`；文本分支将 `HORIZON`、`VERTICAL`、`ALL` 写入同一字段。1、2、3 分别沿水平、垂直、双轴围绕锚点展开纹理 |
| `0x19` | `[LOOP START]` | 无载荷 |
| `0x1A` | `[LOOP END]` | i16 |
| `0x1B` | `[CLIP]` | 四个 i16 |

这张表记录存储布局及已核对的字段赋值，不等同于参数运行时效果的完整语义文档。未知编号、错误区段、越界索引、截断或末尾剩余数据均产生明确错误，不根据资源路径添加特判。

## 文本标签

EXE 的 `0x00899460` 返回全局开关。项目在同一归档内按公共 `script::decode_content` 分类，不推断该开关在原客户端何时切换。文本使用公共词法器、反引号字符串和数值读取器，`text_encoding` 记录正文编码，`offset` 使用解码后 UTF-8 字节偏移。解析失败不会换另一种格式重试。

`ani-exe.json` 的 `text_switch_table` 列出 23 个文本编号、原始标签、注册写入地址和分支地址。下面的编号是文本表下标。结构中的 `Parameter.code` 对应上表二进制字段，不能直接套用文本下标。

| 文本编号 | 标签 | 实际读取与结构表示 |
| --- | --- | --- |
| 0、1 | `[LOOP]`、`[SHADOW]` | 整数非零为真。LOOP 属全局，SHADOW 在没有当前帧时属全局，有当前帧时写入帧 `+0x80` |
| 2 | `[FRAME MAX]` | 一个整数。调整帧数，尚未填写的帧无图像、位置为零，不补造参数。后面的帧标志仍可扩展容器 |
| 3 | `[COORD]` | 一个整数，取低字节 |
| 4 | `[SPECTRUM]` | 一个整数，随后按下文的子标签顺序读取 |
| 5、6 | `[IMAGE]`、`[IMAGE POS]` | 反引号路径和 i32 图像帧号，位置为两个 i32。相同路径共用索引，空路径不赋图像 |
| 7、8 | `[IMAGE RATE]`、`[IMAGE ROTATE]` | 分别为两个和一个 f32，保存位模式 |
| 9、10 | `[RGBA]`、`[INTERPOLATION]` | 四个整数依次取低字节，插值开关按整数非零判断 |
| 11 | `[GRAPHIC EFFECT]` | 反引号名称按下文映射。MONOCHROME 另读三个整数的低字节。SPACEDISTORT 另读两个整数并清空当前图像，见 `0x00ADD4AC–0x00ADD4DE` |
| 12、13 | `[DELAY]`、`[DAMAGE TYPE]` | 延迟为 i32。反引号名称 NORMAL、SUPERARMOR、UNBREAKABLE 分别为 0、1、2 |
| 14、15 | `[DAMAGE BOX]`、`[ATTACK BOX]` | 各六个整数，按出现次序追加到帧的碰撞框列表，可穿插在其他帧参数之间 |
| 16、17 | `[PLAY SOUND]`、`[PRELOAD]` | 声音为反引号字符串。文本 PRELOAD 有一个整数，`0x00ADD831` 仅值为 1 时进入预载调用 |
| 18、19 | `[FLIP TYPE]`、`[SET FLAG]` | 反引号名称 HORIZON、VERTICAL、ALL 分别为 1、2、3。标志保留整数，消费时取低 i16 |
| 20、21 | `[LOOP START]`、`[LOOP END]` | 起点无参数，记住当前帧。结束处读一个完整 i32 次数并清除暂存起点 |
| 22 | `[CLIP]` | 四个整数分别取低 i16 |

`[FRAME000]` 等帧标志在标签查表前单独处理。帧编号按出现次序递增，不按后缀数字跳转。Rust 对 `[FRAME MAX]` 预分配采用非负且不超过 `i16::MAX` 的安全边界，这是本地读取限制。未知标签、未知枚举、缺参和无法按正文读取的字符串引用均报错，不复现原程序日志后继续的容错路径。

`[SPECTRUM]` 先匹配 `[SPECTRUM TERM]`。首次关闭且没有对象时，`0x00ADCCA4` 在读取这个标签后跳出。有对象时依次读取 TERM 的整数、`[SPECTRUM LIFE TIME]` 的整数、`[SPECTRUM COLOR]` 的四个整数和 `[SPECTRUM EFFECT]` 的反引号名称。COLOR 首项在最高字节，统一按内存低字节在前记录为逆序，普通 `[RGBA]` 保持输入顺序。两个效果字段的 NONE、DODGE、LINEARDODGE、DARK、XOR、MONOCHROME 分别为 0 至 5，SPECTRUM 的 MONOCHROME 不再读取额外颜色。

这里验证了标签读取与字段赋值。影子、坐标系、预载 I/O、残影绘制和音频设备播放没有在本轮做完整运行时验证。二进制 `to_bytes` 明确拒绝文本模型，避免文本专有参数或 32 位次数被截断。

## 全量结果和未解决条目

归档中共 78,727 个 `.ani`。其中 22 个文本全部解析，共 90 帧，逐行独立解析的结构摘要与 Rust 一致。78,692 个二进制中有 78,589 个完整解析，共 394,403 帧，逐条重编码与原始解密字节完全一致。独立 Python 解析的结构摘要、参数次数、涉及文件数和诊断路径集合均与 Rust 一致。另有 13 个空条目单独统计。

103 个二进制条目的路径、原始条目 SHA-256 和错误位置见 [inventory.json](generated/inventory.json) 的 `binary_ani.errors`。`tests/test_ani.py` 中的 `test_diagnose_all_binary_exceptions` 对全部异常逐条复核。

- 94 个仅在独立 Python 诊断中把 `[LOOP END]` 改成四字节试读即可完整对齐。例如 `passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/animation/start_pointmark.ani` 在按目标布局读取后剩余两字节。原二进制指令 `0x00ADC0E4` 符号扩展 i16，`0x00ADC12F` 推进两字节，Rust 仍执行两字节读取。
- 7 个使用图形效果值 6，例如 `passiveobject/character/gunner/animation/veiledcut/fastknee2.ani`。目标 EXE 的 `0x00ADBF73–0x00ADBFE2` 分支明确返回失败，不能移用文本 SPACEDISTORT 分支。
- 2 个 `welcome_of_seria.ani` 条目具有相同的 SHA-256。图像路径数量字段为零，后续却包含路径数据，目标布局无法形成有效记录。

以上数字按严格归档检查统计，未消费的尾字节仍保留为归档诊断。

这些静态诊断不能推导出“官方运行时必然拒绝全部 103 个条目”：原函数不实施同样严格的边界及结束位置检查。除明确返回失败的分支外，运行时表现仍待验证；也尚未确定这些文件为何采用不同布局。

正式读取不自动修正条目，也不修改客户端素材。

## 命令和验证

```text
cargo run -p dnf-tools --bin pvf-tool -- ani PATH_TO_SCRIPT_PVF character/swordman/animation/stay.ani
cargo run -p dnf-tools --bin pvf-tool -- ani PATH_TO_SCRIPT_PVF monster/newmonsters/goblin/action_sample/animation/attack1.ani
cargo run -p dnf-tools --bin pvf-tool -- ani-verify PATH_TO_SCRIPT_PVF
```

`ani` 输出单个文件的结构。`ani-verify` 统计全部 78,714 个非空 ANI，解析 78,611 个、394,493 帧，二进制另行校验重编码。存在上述 103 个诊断时退出码为 1。`inventory` 分别在 `binary_ani` 和 `text_ani` 下保存结构摘要与诊断，独立保留文本词法分类 `text_lexed`。

Python 构造归档覆盖两种格式的全部标签入口、二进制逐字节截断、缺失图像帧字段、条件颜色参数、重复标签、非有限浮点位、负数数量、错误区段、错误索引和未知编号。证据检查另行核对 EXE 整体哈希、各范围哈希、分支表和字符串。

`tests/reference_ani_exe.py` 用 Unicorn 隔离执行原声音游标推进、两种循环次数写入、RGBA 和 SPECTRUM COLOR 写入片段，文本整数由测试输入提供。它不执行完整脚本词法器或声音转换函数。`tests/test_scene_game_animation.py` 通过离屏场景检查两套时钟的 65536 次循环声明、标志、零长重复声音和空图像路径。

重现本地静态证据：

```text
python tools/exe_disasm.py --range 0xADB420:0xADC181 --range 0xADE0FE:0xADE165 --range 0xAE0AA0:0xAE0C9A --range 0xADC2B4:0xADCA08 --range 0xADCBDA:0xADDA64 --range 0xADC210:0xADC2B4 --range 0xADCA08:0xADCBDA --range 0xAD68B0:0xAD6905 --range 0xAE2340:0xAE2369 --range 0xAE2060:0xAE2130 --ani-tables --output artifacts/ani-exe.json
```

Capstone 只用于 Python 静态证据工具，不进入 Rust 运行时。以上所有操作只读取原始 EXE 和资源。

活动角色从当前主体帧的 `0x0D` 读取 `[DAMAGE TYPE]`。原 `AE0AA0` 把帧记录的 `+30` 初始化为零，`ADA280 → 6B3110` 将选中帧复制到动画 `+6C`，类别位于 `+9C`。未声明帧回到 NORMAL。普通主体的控制端扣血和反应见[公共命中接收](../resources/character-hit-receive.md)，运行时覆盖、描边、受击粒子和技能取消帧见[霸体与技能取消](../resources/character-action-effects.md)。取消帧独立于全局 `[SPECTRUM]`。


## UI 视觉消费者

当同一帧同时声明 `[LOOP START]` 和 `[LOOP END]` 时，原 ADA970 经 ADA280 再次选择当前帧，不复制视觉帧，也不累加本帧延迟。两套时钟都跳过这些无副作用的重复。`tests/test_job_boundaries.py` 用隔离原指令对照重复 3 次时的帧、时间和剩余次数，另用文本 ANI 的 2147483647 次重复检查 Rust 两套时钟。最大值样本没有在原客户端运行。

`dnf_client::animation` 读取这里的结构解析结果，提供 UI 用毫秒时间轴、实例暂停/定位、帧延迟、全局循环、局部重复、RGBA/位置插值和图像变换。证据区间、方法表和实际范围见 [控件消费者证据](evidence/ui-controls-exe.json) 与 [用法](../resources/ui-controls.md)。局部 `[LOOP END]` 的重复次数在二进制中为 i16，在文本中为 i32。游戏与 UI 均按 i32 消费，起点由对应 `[LOOP START]` 保存。图像转换和纯软件混合已经独立验证。原 D3D/GDI 像素等价、音频设备、游戏碰撞和对象生命周期需另外验收。

## ANI 的旋转与缩放

同版本 EXE 的 AD5DED–AD5EA7 在默认分支取帧位置的负值作为变换中心。54A6E2、54A6F9 使用 π 和 π/2，B96144 在构造屏幕矩阵前取负。软件绘制将 IMG 裁剪偏移与 ANI 帧位置一同绕锚点缩放、旋转。面向变化反转横向缩放和旋转方向，帧位置只参与一次变换。女神枪手 Down 的浮空姿势使用这一分支。地址、版本及复核方法见[职业动作](../resources/jobs.md)。

## 实例覆盖与绘制

旋转纹理的屏幕像素中心逆变换、描边和 Metal 对照见[公共绘制路径](exorcist.md#旋转纹素的公共绘制路径)。

4BA080 经 AD8030 写入每帧 +54 和当前缓存 +C0。脚本值是初始值。字段的覆盖只属于该动画实例，不能改共享模板。AD61F0 读取帧边界。AD5DED..AD5EA7 在默认坐标下以 ANI 位移的相反数为轴心，将字段传给 54A6C0。54A825 处理 1、3 的水平宽度，54A8F8 调 BCBD10，再经纹理虚表 +A0 进入 B96EF0..B97116、BBC420。BBC686..BBC812 用九个顶点组成四个象限，BBC812..BBC923 和 BBC923..BBCA5B 分别展开水平和垂直两半。镜像部分共用原纹理，轴心处使用相同的纹理边缘。角色转向独立使用缩放符号。局部重绘和实际采样须使用同一组展开后的边界。实例例证见[暴风式](swordman.md)。

# Citris 60 协议差异与客户端本地适配技术说明

本文档归纳原版 Citris 60 客户端（`DNF.exe` 时间戳 `1245993176` / 入口点 `0x0086043F`，配合 `Citris.dll`）与纯 C#（.NET 10）单体服务端之间的协议宽度差异及本机零补丁适配原理。所有协议转换均已原生内化于服务端 [`CitrisCompat.cs`](../src/Citris60.Server/Proto/Core/CitrisCompat.cs)，客户端适配源码位于 [`client_mod/`](../client_mod/)。

## 1. 自研无壳纯净版 `Citris.dll` 与客户端零注入启动

1. **彻底替代原版加壳模块（根治杀软误报）**：
   - 原版 Citris 60 `DNF.exe` 在 PE 静态导入表中强绑定 `Citris.dll!?Citris@@YAXXZ`，而原版 `Citris.dll`（约 9.6 MB）使用高强度 VMProtect 加壳并包含后台远控连接线程（`love_live.citris.net:10005`）及系统 DLL 代码段改写，极易被 Windows Defender 等安全软件隔离删除导致客户端无法启动。
   - [`client_mod/citris_dll/`](../client_mod/citris_dll/) 自研重构了仅约 125 KB 的无壳标准 C/C++ `Citris.dll`，导出 `?Citris@@YAXXZ` 与 `Citris60CleanMarker`，彻底移除私服后门线程、自定义封包加密钩子（保持 `0x0040F620 / 0x00423620 / 0x00B80B10` 原生 2009 标准协议）及冗余监控桩，仅通过 `DNF.exe` 自身静态 IAT 与最小化函数钩子工作，不改写任何系统 DLL 可执行页。
2. **客户端双格式 `Script.pvf` 直读与多语言汉化支持**：
   - 在 `0x00B352B0` (`CPack::Open`) 自动嗅探文件头：遇到标准 GUID 头置 `[self+0x7C]=0`，遇到 Citris AES-CBC 加密头置 `[self+0x7C]=1` 并在 `0x00BF59F0` 注入 32 位十六进制运行时密钥，使客户端与服务端均可直接读取加密或标准格式的 `Script.pvf`。
   - 读取 `citris.ini`（`Lang`、`StringPack`、`ScreenWidth`、`ScreenHeight`）与 `citris_local.ini`，通过 `DNF.exe` IAT 提供跨语言代码页适配（免 Locale Emulator），自动挂载 `Fonts\*.ttf` 私有字体，并在 `0x00B343C0 / 0x00B34320` 将 13 张 `.kor.str` 与外置 `Strings\*.txt`（兼容 MBCS 与 UTF-8 BOM）实时合并。
3. **现代高刷 4K 显卡窗口化与鼠标自适应缩放**：
   - 在 `0x00BCA760` 启用原生带标题栏窗口模式（`windowMode=2`），在 `0x00BAA2E0` 与 `IDirect3D8::GetAdapterModeCount` 钳制显示模式枚举上限（`<= 96`）防止现代高刷显示器栈缓冲区溢出，同时根据客户区与 D3D8 后备缓冲比例实时缩放鼠标消息与 `ClientToScreen` 坐标。
   - `launch_citris.exe` 内嵌纯净版 `Citris.dll`，检测到目标 `DNF.exe` 静态依赖 `Citris.dll` 时自动将旧版加壳模块备份为 `Citris.dll.legacy.bak` 并释放纯净版，直接通过标准 `CreateProcessW`（零远程线程注入）启动游戏。

## 2. 服务端双前端入口与频道握手（`17001` vs `17002`）

服务端单进程同时提供 `17001`（HF2009）与 `17002`（Citris 2009）入口及频道复用监听（按首包第 0 字节 `0x00` 入口帧 / `0x01` 频道命令帧或 500ms 空闲自动下发 `NOTI 1 + NOTI 0` 区分）：
- **入口缓存标志位**：Citris 客户端仅在 `ID 5 -> Reply 6` 首字段缓存标志为 `0` 时才会请求下载频道脚本，并使用 `[elven_guard]` 分类对应的 `config/channel_info_citris.etc`（分类 `0` 对应客户端界面 `E.Asia` 页签）。
- **选角外观兜底**：选角列表（`NOTI 2` `status=2`）对无时装新角色自动补齐 6 部位基础裸装外观行并将演员激活位设为 `1`，避免选角界面模型空白。
- **跳过新手指引门控**：Citris 前端新建角色自动写入 `tutorial_completed=1` 并登记模块 `30` 就绪，首次点击洛兰选图（`CMD 15`）即可直接收到 `NOTI 27`。

## 3. 游戏频道关键协议裁剪与补齐（`FrontendProfile::Citris2009`）

| 方向与协议号 | 协议名称 | Citris 2009 适配规则 |
| :--- | :--- | :--- |
| 上行 `CMD 1` | `LOGIN` | 剥离 HF2009/Citris 账号字符串前的 2 字节保留位；同连接重复登录直接幂等返回 15 字节 `LOGIN_OK`。 |
| 上行 `CMD 24` | `SELL_ITEM` | Citris 请求体为 `space(u8) + slot(u16) + count(u16)` 共 5 字节，自动补齐内部校验字段 `u32(space + slot + count)`。 |
| 上行 `CMD 30 / 31` | `CHANGE_SKILLSLOT` / `BUY_SKILL` | Citris 为单技能树结构，上行前插 `tree = 0`，下行成功回复剥离 `tree` 字节。 |
| 上行 `CMD 33 ~ 36` | 任务接取/放弃/触发/提交 | Citris 任务请求体不含前置 `u16` 命令号，前端自动补齐 `u16(opcode)` 后交由原生任务引擎校验。 |
| 下行 `NOTI 2` (`status=0/1/2/3`) | `USERINFO` | 移除黑钻扩展位、COF 与双天赋尾字节；`status=1/3` 仅保留第一技能树与时装镶嵌串，`status=3` 查看他人面板补齐 3 个前置扩展位并完整保留 33 字节决斗/COF 尾部。 |
| 上行 `CMD 211` / 下行 `NOTI 187` | `SAVE_GAME_OPTION_2` / `GAME_OPTION` | Citris 客户端全局键位表固定为 65 键（`130` 字节）；上行自动扩展至内部 `154` 字节落库，下行严格裁剪回 `130` 字节防止覆盖相邻 `0x0108D780` 游戏设置内存。 |
| 上行 `CMD 222 ~ 274` | 扩展命令段防串台与徽章合成 | 精确重映射副职业/分解摊位/自动售货机/达芙妮徽章合成（`CMD 270 -> 275`），并将加载耗时上报（`CMD 264`）及 `CMD 258` 等客户端独有包拦截至安全分支，杜绝串台误触放弃副职业或切换双天赋。 |
| 下行 `NOTI 217 / 220 / 230` | 副职业分解师多人摆摊 | 开摊广播 `NOTI 220`，跨玩家付费分解原子结算手续费与磨损并向摊主推送 `NOTI 217`，收摊将内部 `NOTI 231` 映射为原版 `NOTI 230 (CLOSE_DISJOINT_STORE)`。 |
| 下行 `NOTI 13 / 14` | 背包与增量物品更新 | 装备与消耗品保持 2009 字段宽度；时装条目完整保留 30 字节镶嵌孔数据（单条时装更新 58 字节）。 |
| 下行 `NOTI 19` | `SKILL_INFO` | 裁剪第二技能树，仅下发第一树的主动/被动技能列表。 |
| 下行 `NOTI 28 / 29` | `DUNGEON_INFO` / `START_MAP` | `NOTI 28` 截断为原版 `0x429CC4` 读取的 8 字节；`NOTI 29` 将怪物位置索引从 `u32` 转为 `u8`（每只怪 11 字节）。 |
| 下行 `NOTI 35` | 通关翻牌结算 | 按会话最近一次 `NOTI 120` 活动状态折叠新增宠物经验与组队活动经验字段为旧版 46 字节经验头，修复翻牌界面不显示卡牌问题。 |
| 下行 `NOTI 37` | 角色经验/等级同步 | 移除第二技能树 SP 字段，由 26 字节裁剪为 23 字节，防止后续胜点字段错位。 |
| 下行 `CMD 83` 回复 | `UPGRADE_ITEM` | 强化成功回复裁剪尾部扩展字节，同时服务端强化表兼容旧版 PVF 10 列与 15 列格式。 |

## 4. PVF 兼容性增强

服务端 PVF 加载器同时兼容 Citris 60 GUID 头 `Script.pvf`（如 0928 原包与汉化同源包）与扩展 Citris 数据格式：
- 完整读取连续末尾索引并执行逐条目 CRC32 校验；
- 迷宫网格同时兼容单字母格/门掩码（如幽暗密林旧版格式）与双字母格式；
- 当 PVF 缺少 `etc/ranksysteminfo.etc` 时自动回退读取 `runtime/rank_system.etc`；当缺少 `etc/villageattacked.etc` 时自动跳过怪物攻城模块初始化；
- 同时识别 `[avatar jewel]` 与 `[avatar emblem]` 徽章类型标签；分解机 `additional/big-win` 权重组累计超过 `10000` 时输出启动 `WARN` 日志并按原值加载，不阻断启动。

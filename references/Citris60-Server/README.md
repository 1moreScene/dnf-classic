# Citris 60 Server (`Citris60-Server`)

面向 **DNF 2009 年 60 级版本（Citris 60 / HF2009）客户端** 的 **100% 纯 C#（.NET 10）单体游戏服务端**（`Citris60.Server.exe`）与零侵入原生 x86 客户端适配模块（`client_mod`）。

## 核心特性

1. **纯 C# (.NET 10) 单体多协议架构（零外部网关依赖）**：
   - 全套 PVF 容器解密/CRC32 校验、游戏规则引擎、SQLite 全表事务存储、组队/副本/决斗场状态机及 260+ 项 `ClientCommand` / `ServerNotification` 协议包全部采用现代 C# 13 / .NET 10 编写；
   - 单进程同时承载 **Citris 2009 前端（`17002`）**、**HF2009 前端（`17001`）**、**Bootstrap 控制口（`10005`）**、**Citris 核心频道（`27001`）**、**在线 JSON GM 控制口（`27002`）** 及 **TCP/UDP P2P 中继与 NAT 探测**；
   - 原生内建 16 槽静态表派生 `AES-128-ECB` 上行解密、`ROL6 / XOR 0xB5` 下行帧编码、选角裸装外观兜底、单技能树裁剪（`NOTI 2 / 19 / 37`）、Citris 宽度商店/任务/强化适配及洛兰/单字母迷宫房间与通关翻牌转换。
2. **SQLite WAL 事务加固与停服单文件收敛**：
   - 基于 `Microsoft.Data.Sqlite` + `SQLitePCL` 强类型预编译语句、保存点与 `BEGIN IMMEDIATE` 原子写事务；
   - 运行期开启 `WAL` 并发模式，优雅停服时自动执行 `wal_checkpoint(TRUNCATE)` 并回切 `DELETE` 模式，干净收敛为单个 `runtime/dnf_citris60.sqlite` 存档文件（零 `-wal/-shm` 残留）。
3. **开箱即用 GM 账号、聊天框 `//` 快捷指令与中文管理面板**：
   - 首次建库自动初始化默认测试账号 `test` / `test`，默认开启 `gm_enabled=1` 并赠送 **`1,000,000` 塞拉点券**；
   - 游戏内聊天框直接输入 `//level`、`//gold`、`//cera`、`//item`、`//career` 等指令即可实时生效；
   - 内置原生高分屏感知的简体中文 WinForms 实时监控面板（集成一键启动客户端按钮），同时支持 `--serve` 无头守护模式与 `--check` 自检模式。
4. **无壳纯净版客户端核心与适配模块（`client_mod`）**：
   - **自研无壳 `Citris.dll`（约 125 KB）**：彻底重构替代原版 9.6 MB VMProtect 加壳模块，根治杀毒软件误报删除导致的 `找不到 Citris.dll` 错误；剔除私服远控后门线程与自定义加密钩子，原生支持 **Citris 加密头 / 标准 GUID 头双格式 `Script.pvf` 客户端自动直读**、`citris.ini` 多语言代码页（免 Locale Emulator 零乱码）、`Fonts\` 私有字体挂载、`Strings\*.txt` 外置词条包合并、现代 4K 高刷显卡原生 32 位窗口化及任意分辨率鼠标坐标缩放；
   - `launch_citris.exe`：内嵌纯净版 `Citris.dll`，检测到 Citris `DNF.exe` 时自动备份旧版加壳模块并释放纯净版，以**零远程线程注入**的标准进程启动方式一键拉起客户端；
   - `ijl15.dll` / `citris60_local.dll`：零 CRT 图像代理与兜底兼容层，同时兼顾纯韩服 `HF2009` 客户端窗口化与地址重定向。

## 目录结构

```text
Citris60-Server/
├── Citris60.slnx               # .NET 10 解决方案文件
├── build.cmd                   # 一键构建 C# 服务端与 client_mod 原生扩展
├── start.cmd / start.ps1       # 一键启停脚本（自动初始化 runtime/）
├── src/
│   └── Citris60.Server/        # 纯 C# (.NET 10) 单体服务端源码
│       ├── Core/               # 字节流读写、CP936/CP949 编解码、配置与日志
│       ├── Crypto/             # AES-128-ECB、Zlib、PBKDF2-SHA256 口令哈希
│       ├── Net/                # TCP/UDP 监听、NAT 探测、P2P 中继与频道列表
│       ├── Proto/              # 协议枚举、帧编解码与 CitrisCompat 兼容协议栈
│       ├── Pvf/                # 原版加密/标准 GUID 双格式 Script.pvf 直读器与双向无损转换器
│       ├── Rules/              # 物品经济、成长技能、任务社交、副本掉落全量规则
│       ├── Data/               # SQLite 强类型原语、CharacterStore 全表事务与 DungeonLoader
│       ├── Services/           # GameServices 全局静态目录与掉落/翻牌生成服务
│       ├── Session/            # TownPresence、组队、交易、摆摊、公会、师徒、PVP 注册表与会话主循环
│       ├── Handlers/           # 260+ 项 ClientCommand 业务处理器与 // 快捷 GM 指令
│       └── Ui/                 # 简体中文 WinForms 实时管理面板
├── client_mod/                 # 32 位客户端原生注入模块 (ijl15.dll / citris60_local.dll / launch_citris.exe)
├── config/                     # 运行目录默认配置模板（server.ini、频道、评级表与 script/ 规则表）
├── build_tools/                # MSVC x86 工具链自动发现脚本 (供 client_mod 编译使用)
├── docs/
│   └── CITRIS_NATIVE.md        # Citris 60 协议差异与客户端适配技术文档
└── tests/                      # 自动化验证套件（PE 字节级校验 + 全链路端到端回归）
```

## 编译构建

环境要求：
- **.NET 10 SDK**（编译 `Citris60.Server`）
- **Visual Studio 2019/2022 Build Tools（C++ x86 组件）**（仅编译 `client_mod` 下的 32 位客户端注入 DLL）

```powershell
cmd /c "build.cmd"
```

编译产物（统一输出至根目录 `Release\`，均已通过 `.gitignore` 忽略）：
- **服务端单文件本体**：`Release\Citris60.Server.exe`（自包含 .NET 10 运行时、SQLite 原生引擎与全套默认配置模板，免安装运行时、零外部 DLL）
- **无壳纯净版客户端模块**：`Release\Citris.dll`（标准 32 位无壳 PE，完整实现双格式 PVF 直读、多语言词条包与现代显卡窗口化，零杀软误报）
- **客户端单文件启动器**：`Release\launch_citris.exe`（内嵌纯净版 `Citris.dll` 与兜底适配层，支持自动补齐缺失 `Citris.dll` 并零注入拉起客户端）

## 运行准备与一键启停

1. **支持双格式 `Script.pvf` 原生直读**：服务端原生同时兼容 **Citris 客户端原版加密头 `Script.pvf`**（`AES-128-CBC` 分块目录树加密）与 **标准 GUID 头 `Script.pvf`**。既可将任意一种 `Script.pvf` 放入 `runtime\Script.pvf`，也可直接指向客户端目录下的原版 `Script.pvf`（无需存放两份 PVF，也无需来回手工转换）。
2. 执行根目录启停脚本（或直接双击 `Citris60.Server.exe` 打开中文管理面板）：

```powershell
# 启动带中文管理面板的服务端
.\start.cmd -ServerOnly

# 后台无窗口守护模式启动服务端 (--serve)
.\start.cmd -ServerOnly -Headless

# 指定客户端目录一键启动服务端 + 窗口化客户端
.\start.cmd -ClientDir "D:\Games\Citris60"

# 执行 PVF 解析与 SQLite 数据库完整性自检 (--check)
.\start.cmd -Check

# 优雅停止运行中的服务端（自动合并 WAL 并收敛为单文件 dnf_citris60.sqlite）
.\start.cmd -Stop
```

## PVF 双向无损转换（`--convert-pvf`）

如需使用第三方 PVF 编辑器修改客户端 `Script.pvf` 再导回客户端，可使用内置双向无损转换模块（管理面板亦提供 **「PVF 双向转换」** 按钮；从第三方编辑器导出的 `0x81A79011` 变体在转回 `citris` 格式时会自动重编码为 60 客户端原生 Classic CRC32 校验格式）：

```powershell
# 自动识别输入格式并互转（Citris 加密头 <-> 标准 GUID 头）
.\Release\Citris60.Server.exe --convert-pvf "D:\Games\Citris60\Script.pvf" "D:\Games\Citris60\Script.standard.pvf"

# 显式指定将修改后的标准 PVF 转回客户端可直接读取的 Citris 加密格式
.\Release\Citris60.Server.exe --convert-pvf "D:\Games\Citris60\Script.standard.pvf" "D:\Games\Citris60\Script.pvf" --format citris
```

## 客户端模块部署（`client_mod`）

```powershell
cmd /c "client_mod\build.cmd --deploy D:\Games\Citris60"
```

首次部署会自动将原版 `ijl15.dll` 备份为 `ijl15_real.dll`，并生成默认 `ijl15_plugins.ini` 与 `citris_local.ini`（默认账号 `test` / `test`，640×480 窗口化）。进入游戏后选择 **Cain → E.Asia → Citris → Start Game**。

## 游戏内常用聊天框 GM 指令

使用拥有 GM 权限的账号（如默认 `test` 账号）进入城镇或地下城后，在聊天框直接输入（兼容 `//...`、`/gm ...`、`!gm ...`）：

| 指令示例 | 功能说明 |
| :--- | :--- |
| `//level 60` | 直接设置角色等级（`1 ~ 60`）并重算 SP |
| `//up` / `//down` | 当前等级 `+1` / `-1` |
| `//career 1 1` | 一键设置转职分支（`1~4`）与觉醒状态（`0` 未觉醒 / `1` 已觉醒） |
| `//gold 10000000` | 增加指定数量金币 |
| `//cera 500000` | 增加商城塞拉点券并即时刷新客户端商城余额 |
| `//coin 100` | 增加复活币 |
| `//item 27501` 或 `//item 8 100` | 发放指定物品 ID（省略数量时默认发放 `1` 个） |
| `//skill 10 5` / `//reset` | 设置指定技能等级 / 重置全部技能点 |
| `//quest 101` | 直接完成指定任务 |
| `//killall` | 秒杀当前地下城房间内全部怪物 |
| `//next reinforce` / `//next amplify` / `//next rare` | 下一次强化必成 / 增幅必成 / 天空套合成必出稀有 |
| `//premium blackdiamond 30` | 延长账号黑钻（`blackdiamond`）/ 霸王契约（`monarch`）/ 达人契约（`expert`）天数 |

此外，服务端在 `127.0.0.1:27002` 提供本机单行 JSON 在线 GM 控制接口，发送 `{"account_id":1,"character_id":1,"command":"//gold 10000"}\n` 即可对在线角色实时执行指令。

## 自动化测试

```powershell
# 1. 校验 client_mod/Release/ijl15.dll 导出序号、FF 25 跳板与 no-CRT 导入表（23 项检查）
python tests\verify_ijl15_proxy.py

# 2. 运行纯 C# 单进程服务端全链路端到端回归测试
python -m unittest tests\test_citris60_e2e.py -v
```

# Windows 构建鸿蒙 ARM64 客户端

在仓库根目录双击 `build-hap.cmd`，或在 PowerShell 运行

```powershell
.\build-hap.cmd
```

默认输出到 `artifacts/release/<工作区版本>/ohos-arm64/`。未配置签名时文件名以 `-unsigned.hap` 结尾。构建成功后打印绝对路径、字节数和 SHA-256，重复构建只在验证全部通过后替换同名产物。可用 `--out D:\build\ohos` 更换目录。

**未签名包不能直接装到华为真机。** 本机使用公开的 OpenHarmony 6.0.0.47 SDK 验证打包。华为 HarmonyOS SDK、调试签名和设备运行需要分别验证。

## 首次准备

- Windows x64，项目使用的 Rust stable 和 MSVC 工具链，Python 3.11 或更高版本，Node.js 和 npm，JDK，系统自带的 curl。此次构建使用 Python 3.13、Node.js 22 和 JDK 21。
- 沿用现有 `dnf-client` 素材和发行配置。脚本先找 `dnf-client/native/connection.json`，再找 `artifacts/ohos/connection.json`。两者均不存在时，从现有发行客户端复制 `native/connection.json` 到后一位置，或用 `--connection` 指定。只允许频道 IPv4 地址、端口及公开 DER 证书，不能使用模拟器专用配置。
- 脚本复用项目的 `.venv`，首次缺少依赖时按 `requirements-dev.txt` 安装。自动准备 Rust 目标 `aarch64-unknown-linux-ohos` 和 Hvigor 6.20.0。未配置 SDK 时从华为 SDK Manager 下载 Windows API 20 组件，按固定 SHA-256 校验后解压。SDK、构建工具和临时工程均在 `artifacts/ohos` 内。首次准备需要联网。

## 选择 SDK

脚本优先使用 `--sdk`，依次回退到 `DEVECO_SDK_HOME`、`OHOS_BASE_SDK_HOME` 和公开 SDK 缓存。当前构建配置使用 API 20，最低兼容 API 12。两种 SDK 均使用 Stage 模型和 ARM64 原生库。

| 工具链 | SDK 路径特征 | 生成工程的 runtimeOS | 手机设备类型 |
| --- | --- | --- | --- |
| 公开 SDK | `20/native` | OpenHarmony | default |
| 华为 DevEco Studio 或 Command Line Tools | `sdk/default/openharmony/native` | HarmonyOS | phone |

华为 SDK 路径可以指向安装目录或其 `sdk` 子目录。使用完整的华为工具包时运行

```powershell
.\build-hap.cmd --sdk "C:\Program Files\Huawei\DevEco Studio\sdk"
```

## 调试签名

使用包名 `org.dnfclassic.client` 的调试证书和包含测试设备的调试 Profile。将以下 JSON 保存在仓库外，例如 `D:\private\dnf-sign.json`。相对路径按该文件所在目录解析。

```json
{
  "keyAlias": "你的密钥别名",
  "keystoreFile": "debug.p12",
  "appCertFile": "debug.cer",
  "profileFile": "debug.p7b"
}
```

在当前 PowerShell 会话中设置 `DNF_OHOS_STORE_PASSWORD`。私钥口令与密钥库口令不同时，另设 `DNF_OHOS_KEY_PASSWORD`。可以通过 `Read-Host -MaskInput` 在 PowerShell 7 中交互读取，避免口令进入命令历史。

```powershell
$env:DNF_OHOS_STORE_PASSWORD = Read-Host -MaskInput '密钥库口令'
try {
    .\build-hap.cmd --sign-config D:\private\dnf-sign.json
} finally {
    Remove-Item Env:DNF_OHOS_STORE_PASSWORD
}
```

也可将 `DNF_OHOS_SIGN_CONFIG` 设为上述配置路径，再运行同一个一键脚本。脚本使用 SDK 的 `hap-sign-tool.jar` 签名、验签并核对提取的 Profile，错误时停止。签名材料不进入 HAP 资源目录。调试签名和真机安装方法见[华为开发者文档](https://developer.huawei.com/consumer/cn/doc/harmonyOS-faqs/app-debugging-faq-0005/)。

## 原生入口和验证范围

- ArkTS 的 EntryAbility 管理窗口，XComponent 报告物理尺寸和触点。ArkTS 与 Rust 通过 N-API 传递事件。后台暂停设备回调并解除触点捕获，表面重建时保留游戏会话。
- Rust 复用 `characters::run_cli`、`App::prepare`、移动端宽屏投影、多点触控、按键设置、GLES 纹理和物理文字合成。OHAudio 接收公用混音线程预混并重采样的双声道音频。
- 包内 `resources/resfile/dnf-client` 由 `Context.resourceDir` 只读访问。PVF、NPK 和 OGG 沿用只读映射，角色设置和锁放在 `Context.filesDir`。客户端图标复用仓库已有的移动端鬼剑士按键图。
- 打包自动核验 ARM64 ELF、N-API 注册入口、动态依赖、Ark 字节码、应用清单、资源索引和全部游戏资源摘要。以下脚本还会独立重新生成资源清单，反汇编实际包中的 Ark 字节码检查原生模块导入。使用其他频道配置时将 `DNF_TEST_CONNECTION` 指向同一个文件。

```powershell
$env:DNF_TEST_HAP = (Resolve-Path 'artifacts/release/0.1.0/ohos-arm64/*unsigned.hap').Path
.\.venv\Scripts\python.exe -X utf8 tests/test_ohos_package.py -v
```

这些检查不覆盖真机上的首次启动、输入法、音频播放、震动、前后台恢复或登录。真机检查时可使用 HiLog 的 `DNF` 标签确认首帧与表面错误。

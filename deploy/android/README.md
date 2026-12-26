# Android ARM64 与 x86_64 测试包

在 Windows 上使用项目 Python 环境、JDK 21、Android SDK Platform 36、Build Tools 37.0.0、NDK r27d 和 Rust 的 `aarch64-linux-android`、`x86_64-linux-android` 目标。由 `ANDROID_HOME` 和 `ANDROID_NDK_HOME` 指定工具路径。

## MuMu 连接本机

使用项目开发服，确认已启动并监听 127.0.0.1:18002。首次启动会生成本地证书。在已确认宿主回环别名为 10.0.2.2 的 MuMu 实例上执行以下打包命令。

```powershell
.\.venv\Scripts\python.exe tools/package_android.py --emulator-host 10.0.2.2 --out artifacts\android\local
```

APK 只带 `runtime/tls/server.der` 公开证书。模拟器将频道和服务器公告中的回环地址映射到 Windows，保留真实端口和原 TLS 身份。重新签发本机证书后需要重新打包。该地址仅用于模拟器，物理手机需要其能访问的独立部署配置。

## 其他部署

使用对应部署发布的公开频道配置，确认其客户端与工作区的 Script.pvf 一致。

```powershell
.\.venv\Scripts\python.exe tools/package_android.py --connection "D:\DNF Classic\dnf-client\native\connection.json" --out artifacts\android\release
```

生成的 APK 使用用户目录下的独立测试证书。打包流程校验两个架构的入口、16 KB 页面和文件对齐、签名与资源摘要，已有同名输出会保留。首次启动把资源解到应用私有目录，后续启动复用。卸载会清除应用内设置。Launcher 和 Game 仅负责 Android 系统启动、文件展开和刷新率请求。Rust 的 NativeActivity 入口沿用现有登录、按键、窗口和渲染实现。

## 触屏操作

移动端在城镇显示双圈摇杆，决斗等待室另有跳跃，战斗中另有职业普攻、跳跃和技能指令键（默认 Z）。各控件按触点分别捕获，可以同时移动和攻击。摇杆下有城镇交互目标时，原地轻点仍走原有点击流程，拖出死区后只控制移动。其他区域保留单指左键操作。展开小地图时仍可在窗口外移动和攻击。菜单与模态弹窗保留触控画面并拦截角色输入，点菜单外只收起菜单。失焦或取消触摸时释放对应输入。

摇杆分为 32 个方向，内圈普通移动，外圈奔跑。城镇沿用既有移动动画和速度上限，副本与决斗沿用角色状态及属性。城镇联机仍发送原有坐标、八向和速度，远端预测仅能近似中间方向。详见[触屏战斗控件](../../docs/resources/mobile-controls.md)。

## 性能基准

选用 [iQOO Z11 8 GB + 256 GB](https://www.vivo.com.cn/vivo/param/iQOOZ11) 的天玑 8500、Mali-G720 MC8、Android 16、2800 × 1260 作为国内中端机测试配置。另可用 [OPPO K15 Pro](https://www.oppo.com/cn/smartphones/series-k/k15-pro/specs/) 交叉检查。机型用于选定实测条件，不代表市场占有率。

窗口请求 120 Hz，已处于更高刷新率的屏幕按当前刷新率请求。目标为持续战斗稳定 120 FPS，每帧预算约 8.33 ms。系统和屏幕可能限制实际刷新率。记录测试时的设备型号、系统、屏幕模式、渲染后端、画质、房间及参战人数，分别检查普通战斗和多怪、密集特效持续战斗，保留热机后数据。

```powershell
python tools/benchmark_android.py 127.0.0.1:16384 --seconds 30
adb logcat -v time | Select-String 'DNF_FRAME|DNF_AUDIO|DNF_CHANNEL|renderer='
```

每 120 个成功提交的帧间隔记录一行，失焦、切换地图后重新计数。新版采样脚本的 by_map 按 MAP 文件路径统计更新、录制、绘制和呈现的平均微秒数，路径为空时无法区分具体页面。平均提交 FPS 为 `120 × 10^9 / ns`，`p95_ns`、`p99_ns` 和 `max_ns` 为该组帧间隔分位数和最大值，单位为纳秒。提交时间不能证明每帧已由屏幕显示，需另核对系统合成器的实际呈现间隔和丢帧。尚无真机战斗数据。

## MuMu 实测记录

2026-12-26，同一台 MuMu 12 实例，Android API 32，屏幕 2560 × 1456，系统报告 240 Hz。以下为 SurfaceFlinger 中游戏图层的相邻呈现时间统计。两个登录页样本均在 Rust 编译结束后取得。

| 测试场景 | 采样时长 | 显示 FPS | 帧间隔 P95 |
| --- | ---: | ---: | ---: |
| 旧包登录页，ARM64 转译、软件呈现 | 14.62 秒 | 37.42 | 33.33 ms |
| 本地服包登录页，x86_64、GLES 呈现 | 15.18 秒 | 235.45 | 4.17 ms |
| 本地服包登录通过后 | 30.17 秒 | 233.44 | 4.17 ms |

该模拟器没有可用的 Vulkan 适配器。表中早期 GLES 版本使用 640 × 480 的逻辑画布。当前版本采用[移动端宽屏视口](../../docs/resources/mobile-viewport.md)，高清文字另行合成。架构和呈现方式同时变化，表中结果不能单独归因于其中一项。登录后样本未标注战斗场景，不作为真机战斗验收。

Android 设备输出在支持时使用 48 kHz，游戏仍按 44.1 kHz 混音。AudioFlinger 的正常帧数为 1024，实测回调最大为 1026 帧，约 21.38 ms。旧的两个 10 ms 预混块不能独立满足一次这种请求。当前按两轮各向上取整到 3 块，共预混 6 块。DNF_AUDIO 的 missing 统计设备回调取不到混音帧时填入静音的输出帧数。首个 5 秒窗口有 198 帧缺样，此后登录页和登录后两次采样中均为零。该计数不包括系统混音器到扬声器之间的链路。

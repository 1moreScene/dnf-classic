# 客户端资源内存与预读

## 图像归档

macOS 的 [Assets](../../crates/client/src/assets.rs) 挂载 NPK 时仍校验整包。每一条 IMG 的位置和 SHA-256 取自同一份快照，登记完成后释放包正文。加载 UI 和角色动作的 ANI 时，用其中的图片路径发起[后台预读](../../crates/client/src/assets/image_io.rs)。预读队列限制为 64 个未处理任务和 8 MiB 待用正文。已消费或过期的任务不再保留，下次需要时可以重新读取。

预读未赶上时，当前帧按原偏移读取必需的条目并复核摘要。读取失败、文件截断或摘要错误会报错。已在缓存中通过校验的内容可继续使用。图像解码、贴图精度和 8 MiB 压缩正文、16 MiB 解码帧的原有软预算保持不变。设置 `DNF_ASSET_MEMORY_PROFILE=1` 可查看预读命中和按需读取次数。预读不能保证所有首次读取都在后台完成。

## PVF

macOS 通过 [FileBytes](../../crates/pvf/src/archive.rs) 在私有临时目录创建 PVF 副本，按只读方式打开，解除目录项后再映射。当前 Apple Rust 标准库的 `fs::copy` 在同卷 APFS 上优先使用写时复制。源文件被覆盖、截断或替换时，已打开的归档仍用原快照，新打开的归档使用新文件。系统回收干净的文件页后，按需重新调页。临时目录不可用或映射失败时回退到内存快照。

目录解析、条目校验及登录使用同一份数据。内存传入的归档、其他类型的桌面资源及原有 Windows 和移动端映射保护条件保持不变。Android 和鸿蒙只在独占持有 PVF 时主动请求回收扫描页。

## 音频和性能复测

[音频资源与设备](audio.md)说明了混音块、起音、换曲、设备重建和统计口径。前台测试使用 macOS 的 Metal 和 854×480 宽屏。两版通过同一构建配置生成，分别保留各自的程序及战斗示例，使用同一份游戏资源。将 `BEFORE` 和 `AFTER` 分别设为两份构建目录，目录名应不同。`RESULTS` 指向新的测试输出目录。

```sh
cargo build --locked -p dnf-client --features probe --bin dnf-client --example battle_benchmark
python3 tools/benchmark_asset_streaming.py "$BEFORE" "$AFTER" --output "$RESULTS" --frames 3600 --warmup 120 --rounds 3
```

脚本按轮次交换顺序。记录每次成功提交到下一次提交的间隔，包括事件循环与绘制。帧率表示每秒成功提交次数，不代表屏幕实际刷新率。测量中失焦或开启垂直同步的轮次不能用于前台性能比较。战斗场景检查至少 40 只怪和一次 480 层命中。系统物理占用取自进程 `ri_phys_footprint`，在相同预热区间之后取中位数。另启进程获取系统堆快照，避免采样暂停干扰帧时间。内存映射的干净文件页仍可能计入驻留内存。

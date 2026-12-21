# 深渊派对的守护者、封印房间与声音

本机依据为 `raw-exe/DNF.exe`（SHA-256 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`）与 Citris-60 的 `Script.pvf` 50325（SHA-256 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`）。本节记录资源依赖与检查范围。

## 守护者投掷物

守护者 1006 的 `monster/skeleton/skeletonhellgatekeeper.mob` 在 `[throw attack]` 的 `[attack index]` 5、`[throw frame]` 7 使用 `[passive object index]` 30504。原来的收集只跟随文件名，读取了 `Particle/MagicStick.ptl`，遗漏由编号创建的对象。`passiveobject/passiveobject.lst` 将 30504 指向 `passiveobject/monster/skeleton/magicstick.obj`。

| OBJ 声明 | ANI | IMG | ANI 使用的图像帧号 |
| --- | --- | --- | --- |
| `[basic motion]` | `Animation/MagicStick.ani` | `Monster/Skeleton/Stick/StickOnLand.img` | 0、1 |
| `[add object effect]` 层 100 | `Animation/MagicStickLayer.ani` | `Monster/Skeleton/Stick/StickEffectOnLand.img` | 0 至 5 |

两个 IMG 的来源都是本机 `ImagePacks2/sprite_monster_skeleton_stick.NPK`（SHA-256 `4fecef2d268ec1746507515d3591d994c3b0c53ac3ed7d77227928203cd96980`）。重新打包只取需要的条目，已挂载的 `Skull_Stick.img` 仍由原角色动作使用。

## 依赖边界

- 由 `etc/hellparty.etc` 取怪物组、由 DGN 的 `[seal door map index]` 取封印地图。此版有 43 个地图编号，地图声明的 71 个组涉及 52 个 APC 模板和 22 个 MOB 模板。这是资源范围，不能据此断言所有地图都可以实际进入。
- `--devices` 提供 30507、30518、30519、30528 四种门的动作。`--rooms` 提供特殊地图和常驻怪物的直接图像。`--sealed` 继续沿 MOB 投掷编号、ACT 的 `[CREATE PASSIVEOBJECT]` 编号和 MOB 的 `[equipment]` 相对路径读取对象与装备。装备读取对应 `0x905F12`。本次补入两张投掷图、1050 至 1052 的三张光环，以及常驻怪物攻击对象的 13 张图。已有其他清单提供的图像不重复打包。
- `equipment/monster/cosmofiend/animation_braze/down.ani` 与 `animation_overgrowth/down.ani` 的第 4 帧均写入 `Monster/CosmoFiend/v`、图像号 35 和 120 毫秒延迟。扫描同版全部 ImagePacks2 的 NPK 目录未发现该路径，记入 `missing_ani_images`。打包工具仍要求正常 IMG 引用存在。没有更改 ANI 或以相邻帧替代。
- APC 使用已有角色装扮与装备资源。独立测试核对可选组引用的 383 个装备编号登记，并检查 `avatar-equipment-runtime.json` 及 `equipment-runtime.json` 中的缺图记录。该检查未逐动作绘制每个 APC。
- 开门声音名位于 EXE `0xDCB934`（`HELLGATE_OPEN_01`）和 `0xDCBAE8`（`HELLGATE_OPEN`）。其余声音来自 ACT 帧、ATK 命中声与 OBJ。当前增量清单包含 25 个根标签和 30 条 WAV。`HIT_SOUND`、`MILITIAN_ATK02`、`R_KATANA_HIT`、`R_STICK_HIT` 在同版 `audio.xml` 未登记，保留在 `missing_roots`。

## 本地重建和检查

在已有普通地图、怪物、装备、机关与特殊房间资源的环境中执行下列命令。清单与包保存在本机 `dnf-client`，不随 Git 分发。

```sh
python tools/breakable_resources.py --sealed
cargo build --locked --offline --bin npk-tool
python -m unittest discover -s tests -p test_hellparty_resources.py -v
cargo test --locked --offline -p dnf-client --lib hellparty
```

`dungeon-sealed-resources.json` 挂载 `ImagePacks2/dungeon_sealed_v3.npk`，`sealed-audio.json` 挂载声音增量包。Python 对照原包正文，逐个解码封印门和增量清单内 ANI 所引用的 112 张 IMG 共 1556 个不同图像帧，并与 Rust 核对两张投掷图全部 8 帧的像素摘要。声音测试使用客户端音频处理器逐个播放已登记根标签。以上不验证原版客户端在联网房间的播放时序。

封印房的 `Totem_AreaAppear1.ani`、`Totem_AreaAppear2.ani` 复用 `vanekhazan` 的 `SummonArea.img`，`passiveobject/actionobject/monster/bwanga/animation/crash.ani` 复用城镇升级包的 `Blast1.img`。封印房创建时直接挂载所需共享包，确保未经过升级的角色和独立建房都能读取。`hellparty_magic_stick_pixels` 在正式怪物物件绘制器内创建 30504，在两个朝向分别隐藏主体和附层，检查隐藏前后像素变化。这个测试从 OBJ 创建开始，不依赖怪物 AI 恰好选到指定攻击。

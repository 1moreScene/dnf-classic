# ACT 严格核查

使用 [Citris60 1.1.0 的映像和归档](monster-act-runtime.md)（Script.pvf 50325）。[逐文件记录](evidence/act-strict.tsv)保留修复前 409 个路径和新增路径，分别列首诊断和各组首诊断。触发器与行为从零编号，隔离检查时只清空其他组内容，保留槽位数量。诊断条数不代表所有错误词元数。

| 原首诊断 | 文件数 | 同版核查 |
|---|---:|---|
| 严格误报 | 2 | AFAE89…AFAF09、AFA1B2…AFA206 读取 CHECK AREA 和 CHARACTER COOLTIME RESET，不调用 AFCF20。四组检查和一组行为均保留后续指令。 |
| 组内标签或选择器 | 264 | AF4DE0、AFA5A0、AFAAED、AFC143 分别处理行为、触发器、WHICH 和行为目标。未识别时提交已有前缀。包括原来首报 IS IN POS 的 120 份。 |
| 参数、子标签或结束符 | 92 | 包括拼写、大小写、缺列、嵌套边界、类别名称误作整数等。AF5379、AF595D、AF5B65、AF6002 在子段内继续找属性，不能把未知属性一概当作主组结束。 |
| 演出或外层写法 | 21 | AF4320…AF4CA5。不能把 SUB ANI WITH XYZ 当成 XY，也不能把行为里的 SPEECH 当成帧台词。 |
| 跨组越界 | 30 | 25 份首报行为、5 份首报触发器。见 AEB69C、AEB6CE、AE3660。保留原编号，诊断列出下标与表长。 |

407 份仍有原档问题。反查项目曾经放行的声明，新增 138 份。按首项计，CHECK TIME 116、SET USE HOMING 11、RANDOM CHECK 7、MOTION 外的 BASE ANI 4。合计 545 份，来自 monster 的 114 份和 passiveobject 的 431 份。未找到这批诊断中能证实由同版提交而仍缺少执行器的指令。没有改动归档，也没有把文件表用于运行时过滤。

## 播放差异

- 267 份含 CHECK TIME，7 份含 RANDOM CHECK，22 份含 SET USE HOMING，集合有重叠。同版分派器均提前结束当前组。原来 840 个组报 IS IN POS，前面已有不识别的 CHECK TIME。09_tile.act 前两组均不执行，第三组仍在第零帧创建 9716。对象本身的跟踪声明仍由 OBJ 读取。
- AF4D8E、AFA50D、AFC3E0、AFC3FC 以子读取器实际消耗的位置恢复。FALL 后的 MOTION 一直读到 /MOTION 或文件尾，不能把内层动作再作为外层行为。错误拼写 /SUMMON MONSETER 也无法结束召唤属性段。SET SAVED TARGET 后的 TRIGGER 重新由外层分派。AI 帧读取、战斗和资源收集共用播放分组。
- AF6FFF、AF7065 的整数读取遇到 FIXTURE 返回零，随后由该名称结束行为，不能附加类别 24。AF90F3、AF910E 读取两项队伍目标。AF87B6、AF87D1、AF87EC 在粒子名后还读取三项坐标。AFC170、AFC190 的 LOAD TARGET 依次读取槽和行为，AFDBAB、AFDBBC 分开求值，缺行为时 AE35D2 → 544B74 返回 −1，不调用行为 0。其他原档异常见[播放核查](monster-act-runtime.md)。
- 运行 `python tests/test_act_diagnostics.py` 逐项比较两种编译结果，并以本地 EXE 的 AF4320…AFC40C 执行分派探针。探针提供切分好的令牌并截取容器提交，不覆盖真实网络、画面或全副本实战。独立查看当前诊断可运行 `cargo run --offline --locked -p dnf-game --example act_diagnostics -- dnf-client/Script.pvf --strict`。

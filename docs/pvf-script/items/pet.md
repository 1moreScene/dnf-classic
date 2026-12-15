# PET脚本标签

由 `tools/item_script_research.py` 从来源 PVF 重建。版本、边界和计数规则见 [调研说明](README.md)。

正文 2 份，注册正文 0 份；标签原拼写 17 个（包含结束标签）。

下列参数是下一标签之前的观测词法形状，不是已经验证的参数语法。同名标签可出现在基础属性、套装、附魔、条件等不同作用域；表格没有将其合并为常驻效果。

| 原标签 | 中文含义与边界 | 含义证据 | 次数 / 文件 | 最常见直接参数 | 首例 | EXE 指令定位 |
| --- | --- | --- | ---: | --- | --- | --- |
| [/attack info] | 结束 [attack info] 段；代码使用的有序 ATK 路径列表 来源：PVF:sample/petsample.pet | 词法结束标记；开始项：原 PET 样例注释；当前支持须另核 | 2 / 2 | 无直接参数 | pet/falcon/falcon.pet:21 | 本次区间无同名直接引用 |
| [/etc motion] | 结束 [etc motion] 段；代码使用的有序动作 ANI 路径列表 来源：PVF:sample/petsample.pet | 词法结束标记；开始项：原 PET 样例注释；当前支持须另核 | 2 / 2 | 无直接参数 | pet/falcon/falcon.pet:18 | 本次区间无同名直接引用 |
| [/int data] | 结束 [int data] 段；PET 专用有序整数，falcon 各参数位置仍须追消费者 来源：PVF:sample/petsample.pet | 词法结束标记；开始项：原 PET 样例注释；当前支持须另核 | 2 / 2 | 无直接参数 | pet/falcon/falcon.pet:27 | 本次区间无同名直接引用 |
| [/string data] | 结束 [string data] 段；PET 专用有序字符串资料 来源：PVF:sample/petsample.pet | 词法结束标记；开始项：原 PET 样例注释；当前支持须另核 | 1 / 1 | 无直接参数 | sample/petsample.pet:35 | 本次区间无同名直接引用 |
| [attack info] | 代码使用的有序 ATK 路径列表 来源：PVF:sample/petsample.pet | 原 PET 样例注释；当前支持须另核 | 2 / 2 | 反引号×1 | pet/falcon/falcon.pet:19 | pet:0x901c07 |
| [basic motion] | 基本动作 ANI 路径 来源：PVF:sample/petsample.pet | 原 PET 样例注释；当前支持须另核 | 2 / 2 | 反引号×1 | pet/falcon/falcon.pet:14 | pet:0x901b8e |
| [direction correct] | 是否面向当前移动方向；旧样例默认 1，本版缺省另核 来源：PVF:sample/petsample.pet | 原 PET 样例注释；当前支持须另核 | 2 / 2 | 整数×1 | pet/falcon/falcon.pet:10 | pet:0x901ada、pet:0x901aeb |
| [etc motion] | 代码使用的有序动作 ANI 路径列表 来源：PVF:sample/petsample.pet | 原 PET 样例注释；当前支持须另核 | 2 / 2 | 反引号×1 | pet/falcon/falcon.pet:16 | pet:0x901bb4 |
| [floating height] | 悬浮高度；旧注释称 0 地面型，大于等于 1 为悬浮型 来源：PVF:sample/petsample.pet | 原 PET 样例注释；当前支持须另核 | 2 / 2 | 整数×1 | pet/falcon/falcon.pet:4 | pet:0x901a24、pet:0x901a35 |
| [gravity] | PET 重力参数；旧注释称默认 1500，当前缺省另核 来源：PVF:sample/petsample.pet | 原 PET 样例注释；当前支持须另核 | 2 / 2 | 整数×1 | pet/falcon/falcon.pet:12 | pet:0x901b67 |
| [int data] | PET 专用有序整数，falcon 各参数位置仍须追消费者 来源：PVF:sample/petsample.pet | 原 PET 样例注释；当前支持须另核 | 2 / 2 | 整数×2 | pet/falcon/falcon.pet:22 | pet:0x901c5a |
| [layer] | PET 绘制层枚举 来源：PVF:sample/petsample.pet | 原 PET 样例注释；当前支持须另核 | 2 / 2 | 反引号×1 | pet/falcon/falcon.pet:6 | pet:0x901a5a、pet:0x901a6b |
| [move speed] | 五项速度：X 基本/斜向、Y 基本/斜向、Z 来源：PVF:sample/petsample.pet | 原 PET 样例注释；当前支持须另核 | 1 / 1 | 整数×5 | sample/petsample.pet:11 | pet:0x901b18 |
| [name] | PET 种类名称，不能据此与 CRE 统一机制 来源：PVF:sample/petsample.pet | 原 PET 样例注释；当前支持须另核 | 2 / 2 | 反引号×1 | pet/falcon/falcon.pet:28 | pet:0x90196d、pet:0x901997 |
| [recovery time] | 攻击后恢复到待攻击状态的时间，不等同 CRE 的 skill recovery time 来源：PVF:sample/petsample.pet | 原 PET 样例注释；当前支持须另核 | 2 / 2 | 整数×1 | pet/falcon/falcon.pet:8 | pet:0x901aa4、pet:0x901ab5 |
| [string data] | PET 专用有序字符串资料 来源：PVF:sample/petsample.pet | 原 PET 样例注释；当前支持须另核 | 1 / 1 | 反引号×1 | sample/petsample.pet:33 | pet:0x901cb6 |
| [width] | X、Y 两轴宽度，像素 来源：PVF:sample/petsample.pet | 原 PET 样例注释；当前支持须另核 | 2 / 2 | 整数×2 | pet/falcon/falcon.pet:1 | pet:0x9019e4、pet:0x9019f5 |

## 反引号内的方括号字符串

以下是参数值，不能当成标签。上下文只表示最近的前置标签，不代替嵌套语法或运行时解释。

| 前置标签 | 原参数值 | 次数 / 文件 | 位置 |
| --- | --- | ---: | --- |
| [layer] | [bottom] | 1 / 1 | sample/petsample.pet:7 |
| [layer] | [normal] | 1 / 1 | pet/falcon/falcon.pet:7 |

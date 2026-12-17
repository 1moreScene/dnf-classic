# .key 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：2732；解密后总字节数：262276；带词法诊断文件：0。

按键流的控制转移、创建指令及异常源文件见 [AI 与 ACT 核对记录](../../ai-act.md)。

内容分类 `text_lexed`：2732 个文件。示例：

- aicharacter/fighter/sr_lyliana/key/5.key
- aicharacter/swordman/jugui/key/x.key
- aicharacter/_weresist/swordman/gladiator/key/jumpattack.key

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/CREATE PASSIVEOBJECT] | 128 | 57 | aicharacter/swordman/bhan/key/illusionslash.key:36 | 结束 CREATE PASSIVEOBJECT 段。 |
| [/SUMMON MONSTER] | 13 | 5 | aicharacter/gunner/flameman/key/f.key:17 | 结束 SUMMON MONSTER 段。 |
| [/switch] | 14 | 14 | aicharacter/priest/deius/key/10step.key:24 | 结束 switch 段。 |
| [CREATE PASSIVEOBJECT] | 128 | 57 | aicharacter/swordman/bhan/key/illusionslash.key:22 | 创建被动对象的声明，编译为创建指令。 |
| [INDEX] | 141 | 62 | aicharacter/swordman/bhan/key/illusionslash.key:23 | 读取对象或怪物索引。 |
| [LEVEL] | 141 | 62 | aicharacter/swordman/bhan/key/illusionslash.key:27 | 读取创建等级。 |
| [MAGIC CIRCLE] | 5 | 2 | aicharacter/gunner/flameman/key/f.key:15 | 启用召唤阵。 |
| [NO EFFECT] | 8 | 3 | aicharacter/_weresist/magician/kasyas/key/h.key:22 | 关闭召唤阵。 |
| [PARTICLE FILENAME] | 128 | 57 | aicharacter/swordman/bhan/key/illusionslash.key:25 | 读取被动对象的粒子文件路径。 |
| [POS] | 141 | 62 | aicharacter/swordman/bhan/key/illusionslash.key:29 | 依次读取 X、Y、Z 坐标表达式。 |
| [RANDOM SELECT] | 2 | 1 | aicharacter/swordman/desyan/key/moth.key:9 | 候选整数表，读取到首个非数值终止符。 |
| [RANDOM] | 7 | 4 | aicharacter/swordman/necromancer/key/corps.key:9 | 范围的两个整数端点。 |
| [SUMMON MONSTER] | 13 | 5 | aicharacter/gunner/flameman/key/f.key:6 | 召唤怪物的声明，编译为召唤指令。 |
| [USE MY BASEPOS] | 140 | 61 | aicharacter/swordman/bhan/key/illusionslash.key:33 | 以自身位置为基准。 |
| [USE MY DIRECTION] | 87 | 36 | aicharacter/swordman/bhan/key/illusionslash.key:34 | 沿用自身方向。 |
| [check state2] | 1 | 1 | aicharacter/_weresist/swordman/blueface2/key/h.key:6 | 此拼写与原入口不符，报告源文件错误。 |
| [exit] | 3 | 3 | aicharacter/priest/deius/key/10step.key:23 | 退出当前按键流。 |
| [import key] | 2 | 1 | aicharacter/_weresist/gunner/choa/key/genari.key:4 | 按所属 AIC 登记的文件路径调用子流，结束后回到父流。 |
| [input] | 6038 | 2716 | aicharacter/fighter/sr_lyliana/key/5.key:1 | 按键、按住时间和转移条件。支持 pass、time、random 与技能编号。combo attack 首段提交 X，其余段数写入角色普通攻击缓冲。 |
| [loop end] | 69 | 68 | aicharacter/_weresist/swordman/gladiator/key/jumpattack.key:29 | 递增当前实例的循环计数，未达到次数则跳回起点。 |
| [loop start] | 69 | 68 | aicharacter/_weresist/swordman/gladiator/key/jumpattack.key:22 | 读取循环次数，登记循环体起点。 |
| [percent] | 29 | 14 | aicharacter/priest/deius/key/10step.key:2 | 百分数乘 100 后截断，累计为选取上界。 |
| [state check2] | 11 | 11 | aicharacter/_weresist/magician/firewitch/key/a.key:6 | 下一输入允许状态 0、11。 |
| [state check] | 836 | 610 | aicharacter/_weresist/swordman/gladiator/key/jumpattack.key:7 | 下一输入允许状态 0、6、11。 |
| [switch] | 14 | 14 | aicharacter/priest/deius/key/10step.key:1 | 按随机数除以一万的余数选择首个上界严格大于它的分支。 |

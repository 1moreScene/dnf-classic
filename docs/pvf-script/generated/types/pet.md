# .pet 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：2；解密后总字节数：1680；带词法诊断文件：0。

样例的标签含义见 [PET](../../items/pet.md)。该表的 Falcon 与装备栏的 CRE 是不同脚本类型。

内容分类 `text_lexed`：2 个文件。示例：

- sample/petsample.pet
- pet/falcon/falcon.pet

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/attack info] | 2 | 2 | sample/petsample.pet:26 | 结束 [attack info] 列表 |
| [/etc motion] | 2 | 2 | sample/petsample.pet:21 | 结束 [etc motion] 列表 |
| [/int data] | 2 | 2 | sample/petsample.pet:31 | 结束 [int data] 列表 |
| [/string data] | 1 | 1 | sample/petsample.pet:35 | 结束 [string data] 列表 |
| [attack info] | 2 | 2 | sample/petsample.pet:24 | 代码使用的有序 ATK 路径列表 |
| [basic motion] | 2 | 2 | sample/petsample.pet:18 | 基本动作 ANI 路径 |
| [direction correct] | 2 | 2 | sample/petsample.pet:10 | 是否面向当前移动方向；旧样例默认 1，本版缺省另核 |
| [etc motion] | 2 | 2 | sample/petsample.pet:19 | 代码使用的有序动作 ANI 路径列表 |
| [floating height] | 2 | 2 | sample/petsample.pet:5 | 悬浮高度；旧注释称 0 地面型，大于等于 1 为悬浮型 |
| [gravity] | 2 | 2 | sample/petsample.pet:15 | PET 重力参数；旧注释称默认 1500，当前缺省另核 |
| [int data] | 2 | 2 | sample/petsample.pet:28 | PET 专用有序整数，falcon 各参数位置仍须追消费者 |
| [layer] | 2 | 2 | sample/petsample.pet:7 | PET 绘制层枚举 |
| [move speed] | 1 | 1 | sample/petsample.pet:11 | 五项速度：X 基本/斜向、Y 基本/斜向、Z |
| [name] | 2 | 2 | sample/petsample.pet:3 | PET 种类名称，不能据此与 CRE 统一机制 |
| [recovery time] | 2 | 2 | sample/petsample.pet:9 | 攻击后恢复到待攻击状态的时间，不等同 CRE 的 skill recovery time |
| [string data] | 1 | 1 | sample/petsample.pet:33 | PET 专用有序字符串资料 |
| [width] | 2 | 2 | sample/petsample.pet:4 | X、Y 两轴宽度，像素 |

# .als 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：7；解密后总字节数：3255；带词法诊断文件：0。

七份 ALS 均由 AnimationLayerScript 读取。首帧图层播放与其他命令的执行范围见[开场漫画与教学副本](../../../resources/opening.md)。

内容分类 `text_lexed`：7 个文件。示例：

- ui/tutorial/openminimapbuttonbase.ani.als
- passiveobject/actionobject/monster/agamemnon/animation/exp/atnenguardexplosionbase.ani.als
- ui/tutorial/getitembuttonbase.ani.als

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [add] | 24 | 7 | ui/tutorial/openminimapbuttonbase.ani.als:4 | 父帧号、图层、动画别名。教学窗口按层号挂接首帧子动画。 |
| [create draw only object] | 4 | 1 | passiveobject/actionobject/monster/nicolas/animation/zombiesummon/ballwork.ani.als:34 | 父帧号、动画别名、三个有符号坐标偏移。保留命令，教学窗口不创建场景对象。 |
| [remove] | 1 | 1 | sample/sample.ani.als:58 | 父帧号、图层、动画别名。移除对应的附加动画。 |
| [use animation] | 28 | 7 | ui/tutorial/openminimapbuttonbase.ani.als:1 | 相对 ANI 路径和别名。命令通过别名查找动画。 |

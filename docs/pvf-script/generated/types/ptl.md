# .ptl 文件与文本标签

[树精丛林的爆炸](../../../resources/jungle-effects.md)由 6B8B40 按创建百分比调整三轴 `[move variable 1]`、`[move variable 2]` 各自的两个整数。此处沿用原 `[gravity]`、`[life time]` 和 `[create area size]`，动画倍率另由 6B8A2C 写入。

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：2321；解密后总字节数：917001；带词法诊断文件：0。

本表列出 PTL 的参数与消费位置。旧韩文拼写按归档配对，原版执行证据与资源缺口见 [PTL 核对记录](../../ptl.md)。

内容分类 `empty`：1 个文件。示例：

- monster/newmonsters/militiaman/militiamanboss/particle/militiamanblood2.ptl

内容分类 `text_lexed`：2320 个文件。示例：

- monster/drake/particle/chain1.ptl
- passiveobject/actionobject/monster/silverspoon/particle/dagger_right_up.ptl
- passiveobject/actionobject/act8/monster/crokhan/particle/teeth.ptl

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/object] | 1300 | 1300 | passiveobject/actionobject/act8/monster/crokhan/particle/teeth.ptl:51 | 结束对象表 |
| [/오브젝트] | 10 | 10 | monster/bantu/bmlanimation/summon/starl.ptl:57 | 结束对象表 |
| [X axis] | 2 | 2 | monster/newmonsters/gbl/acidra/particle/bubble2.ptl:1 | 选择 X 轴，后续运动类型和两对参数写入此轴 |
| [X축] | 4 | 4 | monster/bantu/bmlanimation/summon/starl.ptl:5 | 选择 X 轴，后续运动类型和两对参数写入此轴 |
| [Y axis] | 2 | 2 | aicharacter/gunner/smoke/key/drop.ptl:15 | 选择 Y 轴，纵深位移按 29% 换算 |
| [Y축] | 2 | 2 | monster/bantu/bmlanimation/summon/starl.ptl:14 | 选择 Y 轴，纵深位移按 29% 换算 |
| [Z axis] | 1 | 1 | monster/starfish/particle/tentacle.ptl:17 | 选择 Z 轴，旋转后另加重力位移 |
| [Z축] | 3 | 3 | monster/bantu/bmlanimation/summon/starl.ptl:20 | 选择 Z 轴，旋转后另加重力位移 |
| [changing term] | 524 | 524 | monster/drake/particle/chain1.ptl:21 | 变化区间毫秒数，零表示使用初值 |
| [changing type] | 802 | 797 | monster/drake/particle/chain1.ptl:23 | [keep changing] 持续变化、[keep last value] 保持终值、[ping pong] 往返 |
| [create area rotation angle] | 8 | 8 | passiveobject/actionobject/monster/jeff/particle/bomedestroy1.ptl:15 | 三个整数角度，旋转创建区域的随机偏移 |
| [create area size] | 1142 | 1140 | passiveobject/actionobject/act8/monster/crokhan/particle/teeth.ptl:31 | 三个轴的整数宽度，正值按闭区间取样 |
| [create pos correct] | 15 | 15 | passiveobject/common/particle/firemissileparticlelight.ptl:39 | 非零时在上批和本批中心间按序插值，静止轴保留区域偏移 |
| [creation frequency] | 1302 | 1299 | passiveobject/actionobject/act8/monster/crokhan/particle/teeth.ptl:25 | 浮点数，每秒生成量，-1 为一次生成，零不发射 |
| [creation pos] | 365 | 365 | passiveobject/actionobject/act8/monster/crokhan/particle/teeth.ptl:1 | 三个整数，声明的创建坐标，可被调用者覆盖 |
| [display effect rate] | 895 | 895 | passiveobject/actionobject/monster/shonan/particle/stardust3.ptl:46 | 低、中、高三档生成量百分比，缺省均为 100。自动选档共用三项，单批还受负载上限约束 |
| [gravity] | 1196 | 1190 | passiveobject/actionobject/act8/monster/crokhan/particle/teeth.ptl:19 | 重力参数，作用于旋转之后的 Z 坐标 |
| [how to create object] | 10 | 10 | monster/vehicle/particle/fcatadestroy.ptl:32 | [randomize] 随机或 [in order] 批内顺序，超出表尾保持末项 |
| [landing type] | 1727 | 1726 | monster/drake/particle/chain1.ptl:19 | [pierce] 穿过、[slide] 滑行、[stop] 停止、[vanish] 消失 |
| [layer] | 41 | 41 | passiveobject/creature/belzebuite/particle/belzebuite_overskill_dark.ptl:27 | 图形粒子的地图层，缺省 [normal]，普通层按 Y 排序 |
| [life time] | 2085 | 2083 | monster/drake/particle/chain1.ptl:25 | 粒子寿命毫秒数，零表示不以运动时钟到期 |
| [maximum create number] | 996 | 996 | passiveobject/actionobject/act8/monster/crokhan/particle/teeth.ptl:27 | 整数，单批基数或连续发射的时间限制换算依据 |
| [maximum create time] | 681 | 681 | passiveobject/actionobject/act8/monster/crokhan/particle/teeth.ptl:29 | 发射时间上限，单位毫秒，零表示不限制 |
| [move type] | 3223 | 1979 | monster/drake/particle/chain1.ptl:2 | 当前轴的 [stop]、[straight line]、[sin] 或 [cos] |
| [move variable 1] | 3173 | 1976 | monster/drake/particle/chain1.ptl:4 | 两个整数，直线速度或振幅的初值与终值 |
| [move variable 2] | 271 | 226 | monster/spirit/particle/iceeffectdown.ptl:13 | 两个整数，正弦或余弦周期的初值与终值，单位毫秒 |
| [object type] | 1280 | 1279 | passiveobject/actionobject/act8/monster/crokhan/particle/teeth.ptl:40 | [animation] 图像或动画（默认），[passive object] 被动对象 |
| [object] | 1300 | 1300 | passiveobject/actionobject/act8/monster/crokhan/particle/teeth.ptl:42 | 清空旧表，逐项读取资源名与整数，-1 指向 ANI，图集使用帧号，被动对象使用编号。缺失 ANI 保留原槽位且无可绘制帧 |
| [random range] | 842 | 842 | passiveobject/actionobject/monster/shonan/particle/stardust3.ptl:1 | 整数，控制速度、振幅、周期、变化区间与非零寿命的随机比例 |
| [rotation angle range type] | 1178 | 1176 | passiveobject/actionobject/act8/monster/crokhan/particle/teeth.ptl:35 | [rectangle] 矩形或 [circle] 圆形角度取样，缺省矩形 |
| [rotation angle variable] | 929 | 927 | passiveobject/actionobject/act8/monster/crokhan/particle/teeth.ptl:37 | 两个整数，矩形的水平及垂直范围，圆形仅使用第一项的直径 |
| [rotation angle] | 1012 | 1012 | passiveobject/actionobject/monster/shonan/particle/stardust3.ptl:22 | 三个整数角度，按第三、第二、第一项依次旋转 |
| [start sound] | 6 | 6 | character/common/particle/09childrenday_gg_gn.ptl:56 | 发射启动音效名，交给声音事件消费者 |
| [transparent value] | 351 | 350 | passiveobject/actionobject/monster/silverspoon/particle/shockwave.ptl:11 | 两个整数，按寿命插值的起止不透明度百分比，缺省均为 100 |
| [x axis] | 1654 | 1654 | monster/drake/particle/chain1.ptl:1 | 选择 X 轴，后续运动类型和两对参数写入此轴 |
| [y axis] | 348 | 348 | monster/drake/particle/chain1.ptl:7 | 选择 Y 轴，纵深位移按 29% 换算 |
| [z axis] | 1216 | 1216 | monster/drake/particle/chain1.ptl:13 | 选择 Z 轴，旋转后另加重力位移 |
| [랜덤 범위] | 4 | 4 | monster/newmonsters/bloodbutterfly/mosqueen/particle/dock.ptl:15 | 整数，控制速度、振幅、周期、变化区间与非零寿命的随机比例 |
| [변화 간격] | 4 | 4 | monster/drake/particle/!ms-dragon-breath-floor.ptl:11 | 变化区间毫秒数，零表示使用初值 |
| [변화 타입] | 10 | 10 | monster/bantu/bmlanimation/summon/starl.ptl:29 | [keep changing] 持续变化、[keep last value] 保持终值、[ping pong] 往返 |
| [생성 빈도] | 10 | 10 | monster/bantu/bmlanimation/summon/starl.ptl:40 | 浮点数，每秒生成量，-1 为一次生成，零不发射 |
| [생성 좌표] | 10 | 10 | monster/bantu/bmlanimation/summon/starl.ptl:1 | 三个整数，声明的创建坐标，可被调用者覆盖 |
| [생성각 범위 타입] | 10 | 10 | monster/bantu/bmlanimation/summon/starl.ptl:50 | [rectangle] 矩形或 [circle] 圆形角度取样，缺省矩形 |
| [생성각 변수] | 2 | 2 | monster/drake/particle/!ms-dragon-breath-floor.ptl:34 | 两个整数，矩形的水平及垂直范围，圆形仅使用第一项的直径 |
| [생성공간 크기] | 9 | 9 | monster/bantu/bmlanimation/summon/starl.ptl:46 | 三个轴的整数宽度，正值按闭区间取样 |
| [수명] | 9 | 9 | monster/bantu/bmlanimation/summon/starl.ptl:35 | 粒子寿命毫秒数，零表示不以运动时钟到期 |
| [오브젝트 타입] | 10 | 10 | monster/bantu/bmlanimation/summon/starl.ptl:52 | [animation] 图像或动画（默认），[passive object] 被动对象 |
| [오브젝트] | 10 | 10 | monster/bantu/bmlanimation/summon/starl.ptl:54 | 清空旧表，逐项读取资源名与整数，-1 指向 ANI，图集使用帧号，被动对象使用编号。缺失 ANI 保留原槽位且无可绘制帧 |
| [이동 변수1] | 9 | 5 | monster/bantu/bmlanimation/summon/starl.ptl:8 | 两个整数，直线速度或振幅的初值与终值 |
| [이동 변수2] | 4 | 2 | monster/bantu/bmlanimation/summon/starl.ptl:11 | 两个整数，正弦或余弦周期的初值与终值，单位毫秒 |
| [이동 타입] | 9 | 5 | monster/bantu/bmlanimation/summon/starl.ptl:6 | 当前轴的 [stop]、[straight line]、[sin] 或 [cos] |
| [착지 타입] | 2 | 2 | monster/drake/particle/!ms-dragon-breath-floor.ptl:21 | [pierce] 穿过、[slide] 滑行、[stop] 停止、[vanish] 消失 |
| [최대 생성수] | 5 | 5 | monster/bantu/bmlanimation/summon/starl.ptl:42 | 整数，单批基数或连续发射的时间限制换算依据 |
| [최대 생성시간] | 5 | 5 | monster/bantu/bmlanimation/summon/starl.ptl:44 | 发射时间上限，单位毫秒，零表示不限制 |
| [투명도] | 9 | 9 | monster/bantu/bmlanimation/summon/starl.ptl:37 | 两个整数，按寿命插值的起止不透明度百分比，缺省均为 100 |
| [회전각] | 10 | 10 | monster/bantu/bmlanimation/summon/starl.ptl:31 | 三个整数角度，按第三、第二、第一项依次旋转 |

"""核对本地 60 客户端的决斗场命令写入、通知派发与关键数据消费者。"""
from hashlib import sha256
from pathlib import Path
import json
import struct
from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from exe_disasm import load_pe

ROOT = Path(__file__).resolve().parents[1]
VERSION = '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a'
NOTES = [
    (0xA9BA19,0xA9BB79,'邀请按钮、房主和准备状态、候选检查及打开窗口 59'),
    (0x9927DF,0x992809,'窗口 59 的构造分支'),
    (0x996F30,0x997010,'邀请窗口虚表和控件初始化'),
    (0xA2DE50,0xA2E17F,'关闭、逐行邀请按钮和滚动条'),
    (0xA2E180,0xA2E5BC,'按角色编号筛选、段位差排序和滚动范围'),
    (0xA2D730,0xA2DB8D,'候选头像、段位、名称、职业及已邀请状态'),
    (0xA2DD70,0xA2DE17,'滚动位置加行号，已邀请行不重复发送'),
    (0xA2DB90,0xA2DCAD,'命令 10，场景 4 写入类型 2'),
    (0x425A24,0x425BB1,'通知 7，类型零才读取疲劳及体力，打开窗口 45'),
    (0xA23C71,0xA23D39,'遍历房间的席位查找邀请人，读取标题及词条 1141'),
    (0xA233D4,0xA23491,'同意决斗邀请写命令 11 与类型 2'),
    (0xA23532,0xA23573,'拒绝类型 2 关闭窗口，不发送 11'),
    (0x425BCC,0x425C78,'通知 8 读取应答者、类型和参数'),
    (0x425F4F,0x425F5B,'应答类型 2 返回，不显示组队提示'),
    (0x411616, 0x41168B, '选角读取城镇，查找区域类型 1 的登录门'),
    (0x42945B, 0x4295B0, '通知 24 读取城镇和区域，进入场景 1 并安装地图'),
    (0xB213C0, 0xB214A0, '城镇和区域索引查表，安装城镇地图'),
    (0xB1F630, 0xB1F74D, '按区域脚本路径加载地图'),
    (0x443F80, 0x443F9B, '场景变化分派表'),
    (0x443FF5, 0x444079, '城镇场景绑定地图，决斗频道打开窗口 3'),
    (0x43FDE0, 0x43FE10, '频道类型判断'),
    (0x991E10, 0x991EAD, '窗口 3 的构造分支'),
    (0x9A0BF0, 0x9A0CFD, '房间列表构造与子控件初始化'),
    (0x42E0BF, 0x42E0F7, '空名册直接跳到房间列表刷新'),
    (0x42E23A, 0x42E260, '通知 41 写入房主和比赛模式'),
    (0x42E260, 0x42E2F4, '通知 41 比较本机编号，分别处理入房及离房'),
    (0x42E348, 0x42E362, '通知 41 刷新列表窗口'),
    (0x42EA32, 0x42EA48, '通知 43 更新本人房间'),
    (0x56C470, 0x56C51D, 'CNPvpRoom::setMyRoom 仅非空房间切换场景 4'),
    (0x951741, 0x951753, '场景 4 显示房内面板'),
    (0xB1BEC0, 0xB1BFC8, '决斗模块加载专用待机地图'),
    (0x56C54B, 0x56C601, '按房间席位登记待机角色'),
    (0xB1B9C0, 0xB1BB16, '进房时角色编号乘席位，虚表 +700 保存席位'),
    (0x7A7E40, 0x7A7E57, '角色虚表 +700 和 +704 存取 +2BA4'),
    (0xB1C070, 0xB1C1DF, '重新绑定酒馆，按席位恢复角色及位置'),
    (0x48F720, 0x48F75C, '根据通道索引选择出生矩形'),
    (0x48F550, 0x48F720, '随机落点与角色碰撞修正'),
    (0xB1C2A0, 0xB1C417, '阶段零打开房间、清除结果窗并复位两个标记'),
    (0xA99AD0, 0xA99C10, '设置房间子控件的可见性与坐标'),
    (0x42E824, 0x42E850, '通知 42 先写入房主，再核对当前房间和回房标志'),
    (0x42E850, 0x42E87E, '通知 42 返回待机或登记提前到达'),
    (0x422C00, 0x422C15, '阶段 4 和 5 暂存房间确认'),
    (0xB1DEA9, 0xB1DECA, '检查 +E4 和 +E5 后返回阶段零'),
    (0xA2B790, 0xA2BC50, '频道分类帧、列距及换行'),
    (0xA2BE08, 0xA2C340, '频道标题、等级区间和拥挤度'),
    (0xA49D81, 0xA49DBA, '个人生存战信息窗口按键'),
    (0xA416F0, 0xA41780, '展开和收起生存战信息窗口'),
    (0xA2D3E0, 0xA2D630, '决斗场频道分类、表头和频道按钮'),
    (0x9970E0, 0x997132, '窗口 5 的构造和控件初始化'),
    (0xA2E710, 0xA2E833, '创建房间的标题、密码和候选列表绘制'),
    (0xA2E840, 0xA2E9DC, '标题点击清空、校验与预设编号'),
    (0xA2EAC6, 0xA2EBD4, '展开列表和候选选择'),
    (0xA2EC20, 0xA2ED06, '鼠标定位、初始预设标题和焦点'),
    (0xA2ED10, 0xA2EF99, '创建决斗房间的尺寸和编辑控件'),
    (0xCF8B10, 0xCF8C04, '预设房名表的初始化'),
    (0xA2F970, 0xA2F9B7, '房间列表鼠标命中'),
    (0xA2FA10, 0xA2FF80, '房间列表资源、底部按钮和翻页'),
    (0xA307B0, 0xA31020, '列表分段背景、房间状态与页码'),
    (0xA98156, 0xA985FC, '房名、预览、八席、队别与准备状态'),
    (0xA98662, 0xA9881C, '战场选择层与模式选中帧'),
    (0xA99FD0, 0xA9A333, '房间底图与模式控件重排'),
    (0xA9A95D, 0xA9ADE0, '战场分页、四个选项和确认'),
    (0xA9AF0A, 0xA9B396, '更换战场、准备、开始和关闭'),
    (0xA4C94E, 0xA4C9B0, '创建开场动画'),
    (0xA54C12, 0xA54C60, '决斗 HUD 分派'),
    (0xA5442B, 0xA54438, '场景 4 调用决斗场血条绘制'),
    (0xA4BDC1, 0xA4BDCB, 'Base.img 缓存于 +78'),
    (0xA4C54F, 0xA4C5A8, '+55C 的姓名单行样式，宽 88，居中并描边'),
    (0xA529B0, 0xA52A17, '检查本机角色和决斗房间，区分特殊频道类型 7'),
    (0xA52D4C, 0xA52EBA, '按有效角色排两行，分队按观察状态或组号选择上下行'),
    (0xA52EBA, 0xA53064, '登记下一位，绘制阵营外框、底图、头像框与 24 像素头像'),
    (0xA53127, 0xA53268, '镜头目标、死亡、擂台上场和高亮'),
    (0xA53268, 0xA5334F, '以 HP MP 与各自上限裁切 121 像素槽'),
    (0xA5334F, 0xA5347F, '出战申请闪烁、观察席编号与姓名'),
    (0xA5347F, 0xA53587, '普通频道等级图和姓名'),
    (0xA53587, 0xA53638, '网络状态另行绘制，擂台无人报名时显示下一位'),
    (0xB1C600, 0xB1C650, '按席号向两队的 +198 队列添加非观察席'),
    (0xB1A110, 0xB1A135, '允许绘制擂台下一位的比赛阶段'),
    (0x54A2BA, 0x54A3D1, '原观察目标退出，先查同组再查其他在场存活角色'),
    (0xB1A5E0, 0xB1A686, '读取双方当前出战席'),
    (0xB1ACC0, 0xB1AD2D, '通知 124 写出战席'),
    (0xB1AD30, 0xB1AD69, '读取本组队列首席'),
    (0xB1CF00, 0xB1CF2A, '新轮次清空 +108 的全部八个申请'),
    (0xB1D0E4, 0xB1D1B1, '出战者退出观察并从本组待战队列移除'),
    (0xB1D288, 0xB1D2B3, '仍活着的替补进入观察状态'),
    (0x4A2510, 0x4A2566, '按半周期往返插值'),
    (0xBC7400, 0xBC742A, '最小和最大端点钳制，区间内插值'),
    (0xA477A0, 0xA478D2, '开场动画更新、绘制和四次语音'),
    (0xA48C60, 0xA48F1A, '比赛分秒、百分之一秒和复活提示'),
    (0xA4BE04, 0xA4BE1A, '生存战图集登记'),
    (0xA439B0, 0xA43A2C, '生存战状态和模式分派'),
    (0xA41430, 0xA41780, '双方剩余次数和个人生存战面板'),
    (0xB1C2A0, 0xB1C310, '比赛阶段写入和时钟重置'),
    (0xB1C69D, 0xB1C71F, '阶段二设置开场时长及比赛时限'),
    (0xB1CC12, 0xB1CCB2, '进入战场和地图就绪条件'),
    (0xB1CEB0, 0xB1CEE4, '进入战场解除遮罩'),
    (0xB1CF30, 0xB1CFFC, '擂台换人遮罩和开场'),
    (0xB1DBBD, 0xB1DC4A, '开场结束与比赛时钟扣减'),
    (0xA9D2F0, 0xA9D3DB, '结果图集与计分数字'),
    (0xA9C7D0, 0xA9D096, '按模式绘制胜负及光效'),
    (0xA9D740, 0xA9E274, '按人数定位成绩表和击杀、死亡字段'),
    (0x42FC2E, 0x42FC41, '结果通知进入阶段一'),
    (0xA9EEF0, 0xA9F546, '结果窗口分阶段计时与关闭'),
    (0xA2EFD0, 0xA2EFF3, '观察席跳过个人结果'),
    (0xA9E6D0, 0xA9EC00, '个人结果窗口、胜点和经验词条'),
    (0xB1DD5C, 0xB1DEA9, '等待窗口结束、换场和命令 60'),
    (0x954476, 0x9546B1, '菜单查询频道'),
    (0x56BC90, 0x56BCD0, '按非空席统计登记人数'),
    (0xA48E59, 0xA48F18, '复活等待倒计时'),
    (0xB1DC4A, 0xB1DD2E, '生存战个人和团队次数初始化'),
    (0xB1A140, 0xB1A193, '复活出生区与随机种子'),
    (0x42F64D, 0x42F6D9, '通知 46 读死亡和击杀席位，更新观察视角'),
    (0x422E00, 0x422E12, '通知 132 复位观察开关'),
    (0x5497D0, 0x5497E1, '镜头目标写入 +48 与血条高亮共用'),
    (0xB1BB35, 0xB1BB67, '观察者缺少目标或目标为自己时自动跟随'),
    (0x4DF790, 0x4DFB34, '观察视角顺序选择场上角色并跳过观察者'),
    (0x434BC0, 0x434EF1, '复活通知、位置与 HP MP 重置'),
    (0x434EF1, 0x435037, '逐队出战席及候选'),
    (0x435037, 0x43509C, '切换出战意愿'),
    (0xB1A780, 0xB1A7E4, '更新出战候选标志'),
    (0xB1B170, 0xB1B246, '等待席位申请出战'),
    (0xB1DEDA, 0xB1DF2D, '心跳命令与重新计时'),
    (0x418364, 0x4184B5, '频道应答与弹窗 79'),
    (0x4184EB, 0x418541, '入房应答的八个准备标记'),
    (0x56BD70, 0x56BDB0, '房间座位查找'),
    (0x42E9CE, 0x42EA48, '通知 43 按席位、角色和队别更新已有角色'),
    (0x56BDB0, 0x56BF6E, '更改席位组号，设置观察状态并刷新房间顺序'),
    (0x4DB2B0, 0x4DB2E2, '角色虚表 +1CC 记录 +47C 的组号'),
    (0x43E3F0, 0x43E3F7, '角色虚表 +1D0 读取 +47C 供名单排序、阵营光圈及文字绘制'),
    (0x4DF210, 0x4DF75A, '观察开关 +2E48，移出世界、恢复位置、显示通知'),
    (0x51DAA0, 0x51DD56, '从地图的对象集合移除'),
    (0x4ED0AE, 0x4ED210, '场景 4 的决斗阶段零选择 Rest，只在 Waiting 与 Rest 间切换'),
    (0x4BB450, 0x4BB46C, '虚表 +394 读取 Waiting'),
    (0x7A7D10, 0x7A7D17, '虚表 +600 读取 Rest'),
    (0x7AA2B0, 0x7AA2CC, '职业覆盖的 +600 在特殊状态取 +362C，默认仍取 +2490'),
    (0x56BF90, 0x56BFC6, '首个有效座位区分个人或组队，跳过开放和关闭的空位'),
    (0x4404E8, 0x4407E0, '公共图像预载表起始至第 2E 项 PVP_OnGameNet.img'),
    (0x51C5E5, 0x51C631, '普通层先遍历 +1C 再遍历 +18'),
    (0x4A747F, 0x4A7519, '角色 +1C 以高度系数零投影，传给 +190 第一遍'),
    (0x51BE50, 0x51BE99, '按高度系数投影角色的 Y 坐标'),
    (0x6FEC80, 0x6FECF3, '枪手 +190 调公共绘制'),
    (0x72CAF0, 0x72CB0F, '魔法师 +190 调公共绘制'),
    (0x75A960, 0x75AA1A, '圣职者 +190 调公共绘制'),
    (0x4CE0A2, 0x4CE0B3, '角色公共绘制转交第一次投影和遍次'),
    (0x472AE0, 0x472B67, '伪装按动作通过 +520 设置或清除'),
    (0x7A6F80, 0x7A6F92, '角色 +51C 取 +2134 的伪装状态'),
    (0x4BAE30, 0x4BAE73, '角色 +55C 排除本人及伪装的不同组角色'),
    (0x4C9740, 0x4C987C, '组队战异组角色脚下加算绘制 PVP 图像，帧号为 39 加组号'),
    (0x4E6D43, 0x4E6D96, '角色取用户资料绘制等级与姓名'),
    (0x4B4BE2, 0x4B4C23, '不同组的伪装玩家不显示昵称'),
    (0x4B54B4, 0x4B5552, '决斗场由目标组号覆盖姓名和等级的文字颜色'),
    (0x4B5700, 0x4B5883, '等级和姓名经字体 +54 共用颜色参数'),
    (0xB97E93, 0xB97EB1, '字体 +54 传颜色给 +4'),
    (0xBA74C0, 0xBA7631, '字体颜色交换红蓝分量再交给绘制器'),
    (0x56C020, 0x56C0B0, '设置比赛模式'),
    (0x56C0B0, 0x56C1D0, '房主变化时本房按新席角色显示词条 1607，清准备并刷新房间控件'),
    (0x56C1D0, 0x56C320, '座位请求'),
    (0xA2E9DC, 0xA2EAC6, '创建房间命令写入'),
    (0xA304AE, 0xA30539, '目录选中后打开参战人员窗口'),
    (0xA2F030, 0xA2F0CB, '窗口 4 记录房号和定位'),
    (0xA2F0D0, 0xA2F2C3, '按房间状态和空位控制入房及口令'),
    (0xA2F2E0, 0xA2F709, '参战人员八席和职业信息'),
    (0xA2F720, 0xA2F7C6, '窗口标题和参加决斗按钮'),
    (0xA9B708, 0xA9B7DE, '房主按命中席号开关空位或传入目标编号打开窗口 57'),
    (0x426C02, 0x426C5A, '通知 10 按席号、原因读取，按原因分派'),
    (0x426D1E, 0x426E22, '从本房取原席成员，本人弹窗 43，其他成员写类别 23'),
    (0x9B4386, 0x9B43C7, '踢除确认按钮'),
    (0x9B43E0, 0x9B44D0, '确认时按目标编号重新查席发送 FE'),
    (0x9B44E0, 0x9B45E4, '格式化目标名和弹窗几何'),
    (0x56BD10, 0x56BD4F, '查可用席位'),
    (0xA30666, 0xA30760, '快速进入与练习请求'),
    (0xA997B0, 0xA99880, '练习 AI 表路径与读取'),
    (0xA9BBEE, 0xA9BC35, '练习对手、地图和场景状态'),
    (0xB1D538, 0xB1D5F3, '练习场地图及一号席对手'),
    (0xA97500, 0xA97533, '更换练习对手'),
    (0xB1BCB0, 0xB1BEB1, '移除旧对手，使用 7A2940 创建 APC'),
    (0xA994D4, 0xA9950B, '地图选择项的索引'),
    (0xA992B5, 0xA992D9, '地图索引的两字节写入'),
    (0xA9B86E, 0xA9B919, '比赛模式请求'),
    (0xA973B0, 0xA974FF, '先把本人映射到第零行，网络席号不变'),
    (0xA976A0, 0xA9771A, '由显示行矩形反查实际席号'),
    (0xA97720, 0xA97B18, '按频道、观察席、队伍和准备标记判断能否开局'),
    (0xA97B20, 0xA97C77, '开局条件控制开始按钮及禁用状态'),
    (0xA99B72, 0xA99BCB, '本机选队箭头和下拉框位置'),
    (0xA9A453, 0xA9A63F, '两种下拉列表、条目帧表及布局'),
    (0xA9BC75, 0xA9BDA1, '本人选队后取真实席号发送命令 55'),
    (0xA9BE50, 0xA9C01E, '普通频道发 56，类型 9、10 房主另走 209'),
    (0x440150, 0x44015F, '判断类型 7'),
    (0x4401D0, 0x4401E6, '判断类型 9 和 10'),
    (0x4186AC, 0x41871E, '命令 56 失败码 18、22 和 14 的不同消费者'),
    (0x42E6C5, 0x42E7EB, '通知 42 核对本人房号，地图或模式变更才发送 56 撤销'),
    (0x42E899, 0x42E94B, '通知 43 核对本人房号与模式，模式变更发送 56 撤销'),
    (0x42ECD4, 0x42ED38, '通知 44 读实际席号及准备字节'),
    (0x56BD50, 0x56BD6E, '更新 10DC0E0 的席位标志并跳转 A97B20 刷新按钮'),
    (0x42ED38, 0x42EDCF, '通知 45 读地图索引和模式，进入战斗阶段 1'),
    (0xA63A27, 0xA63AF4, '场景 4 和 9 依发言页选择 5 或 11'),
    (0xA643ED, 0xA64416, '向 A62E80 传入发言类型和文本'),
    (0xA632AE, 0xA632C9, '命令 17 写入发言类型'),
    (0xA63437, 0xA63478, '常规发言写入 UID、零字段和正文'),
    (0xA97EF0, 0xA97F2C, '根据索引定位地图路径'),
    (0xB1CE28, 0xB1CE6D, '加载比赛地图'),
    (0x51E180, 0x51E208, '更新对象后执行普通碰撞，再分派 +2A4 待发送状态'),
    (0x51D8C0, 0x51D948, '外层攻击源 +B4，内层受击者 +DC，受击控制权检查与 +248'),
    (0x4A8E70, 0x4A8E90, '对象 +16C 和本机控制者 10DC134 的比较'),
    (0x4FED50, 0x4FEF2B, '攻击许可、阵营、命中历史、接触框、受击检查与命中'),
    (0x4BDEA0, 0x4BDF35, '主体与附加动画攻击框'),
    (0x4FAF50, 0x4FB38B, '指定接触框、STUCK、随机数与对等命中 13'),
    (0x944608, 0x944860, '解码 13，双方身份查找和六次虚函数回调'),
    (0x4FD040, 0x4FD181, '待发送状态与本机回放'),
    (0x785647, 0x78584E, '鬼剑士当前状态 1A 和 20，成功接触后申请抓取确认'),
    (0x4BC280, 0x4BC362, '受击类别、防御响应、冰冻和石化的可抓取判断'),
    (0x79624F, 0x79631F, '嗜魂之手确认目标'),
    (0x7976E4, 0x7978E5, '裂波斩确认目标、上挑与即时命中'),
    (0x7892F6, 0x7893BA, '裂波斩下劈由施放端派发另一次命中'),
    (0x78AC16, 0x78ACBB, '嗜魂之手吸取由施放端派发命中'),
    (0x5C5110, 0x5C5168, '由受击控制端申请并立即交付状态九'),
    (0x5C5170, 0x5C53D0, '抓取目标位置随附加对象更新'),
    (0x78542E, 0x785550, '抓取释放时在目标控制端提交状态四'),
    (0x75DB6E, 0x75DD22, '虎袭由被抛者控制端发状态和直击'),
    (0x524FE3, 0x524FF8, '出血槽创建循环 ANI'),
    (0x524AAD, 0x524AC2, '保存槽 +8 的动画实例'),
    (0x526460, 0x5264B5, '按状态编号选择绘制分支'),
    (0x5266CB, 0x52682F, '出血叠色及槽 +8 的前层动画绘制'),
    (0x528470, 0x5284C5, '出血结算节拍'),
    (0x528A7E, 0x528AA7, '更新出血节拍并播放声音'),
    (0x4CBE6E, 0x4CBFEB, '死亡请求检查控制权、当前状态和待发状态，状态九不自行倒地'),
    (0x4CCB8A, 0x4CCBE6, '倒地后申请状态五及参数一'),
    (0x4ED097, 0x4ED0AE, '角色公共动作分派'),
    (0x4ED210, 0x4ED28C, '状态五读动作时钟，满一秒调用虚表 +70C 并设置一次性标记'),
    (0x4DE950, 0x4DEA1F, '本机角色在决斗场上报最后攻击者编号'),
    (0x4BE060, 0x4BE223, '控制端 HP 请求、发送与 +410 实际写入'),
    (0x943C40, 0x943C63, '收到 0C 后以 +410 写入远端角色'),
    (0x72C3D0, 0x72C3D9, '魔法师转交公共角色 HP 入口'),
    (0x4CF2A0, 0x4CF2B9, '各职业写入 HP 时先调用 IRDCharacter 公共入口'),
    (0x4EF6D2, 0x4EF731, '实际写入 HP 后检查场景 4、死亡与 56BF90 分队'),
    (0x4EF731, 0x4EF7A1, '遍历八席 +288，排除 +6DC 和 +400，按 +1D0 比较存活同组角色'),
    (0x4EF7A1, 0x4EF88D, '54AAC0 慢动作，创建最后一击前景 ANI，按角色三轴与 +210 定位，关闭受击框'),
    (0x4BA680, 0x4BA6A4, '前景对象构造使用 4A1690 和 D248F4'),
    (0x4C3940, 0x4C3A28, '对照领主最后一击的 ANI 和绘制层'),
    (0x4C3F1A, 0x4C3F8C, '对照领主慢动作和 R_STAGE_FINALE 分支'),
    (0x7A7E00, 0x7A7E17, '读写 +2C7E 不在场标志'),
    (0x43E430, 0x43E437, '角色 +210 读 +1F0'),
    (0x7A7030, 0x7A7040, '角色 +2F4 写入受击框开关'),
    (0x54AAC0, 0x54AB4D, '以实际时刻启动慢动作并写入速度参数'),
    (0x550468, 0x550476, '世界每帧调用 549430'),
    (0x549430, 0x5495A6, '按实际时差切换速度并恢复'),
    (0x4EF550, 0x4EF5F9, 'HP 减少量'),
    (0xB19F80, 0xB19F94, '按席位累计 HP 减少量'),
    (0xB1A2F0, 0xB1A620, '死亡与观察目标'),
    (0xB1AC67, 0xB1ACB1, '房主发送八个累计值'),
    (0x42F6D9, 0x42FC29, '胜负与个人结果'),
    (0x42FDE8, 0x42FFAF, '战绩与等级'),
    (0x430172, 0x430403, '排名统计报告'),
]


def evidence():
    """从 PE 节区反查地址。输出证据区间摘要和发包位置，避免分发原程序。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    digest = sha256(raw).hexdigest()
    if digest != VERSION:
        raise ValueError('需要重新核实该版本的函数与地址')
    jumps = {str(i): f'{struct.unpack_from("<I", raw, offset(0x438438 + i*4))[0]:08X}'
             for i in (7,8,10,*range(41, 50),124,125,132)}
    cs = Cs(CS_ARCH_X86, CS_MODE_32)
    ranges = []
    for start, end, meaning in NOTES:
        body = raw[offset(start):offset(end)]
        calls = {f'{addr:08X}': target for addr, _, op, target in cs.disasm_lite(body, start)
                 if op == 'call' and target in {'0xb3ca20','0xb3cb00','0xb3db10','0x40f480',
                                                '0x422b30','0xb19f80','0xa97ef0','0xb03c90',
                                                '0x7a2940','0xb1bcb0','0xb1a260','0xb1c2a0',
                                                '0xadabe0','0xad9230','0x4498c0','0xbc9630',
                                                '0xa2ed10','0xbb1b10','0x985320','0x92b830','0xb2eb90','0x981ed0',
                                                '0xc5b58a','0xc5bbed','0x990880',
                                                '0xbac6e0','0xbcbaf0','0x5847c0','0xb90810',
                                                '0xa477a0','0xa48c60','0xa9c7d0','0xbc3c70','0xa9eef0',
                                                '0xa9d740','0xa9e6d0','0xa2efd0','0xa416f0',
                                                '0xb213c0','0xb1f630','0x43fde0','0x951100','0x9a0bf0',
                                                '0xa2fa10','0x56c470','0xa30030','0x445410',
                                                '0xb1b9c0','0xb1c070','0x54a070','0x56bc80',
                                                '0xa97720','0x56c290','0x56bf90','0x4401d0',
                                                '0xa529b0','0xa41f20','0xb1a5e0','0xb1ad30','0xb1acc0',
                                                '0xb1cf00','0xb1a780','0x4a2510','0xbc7400','0xc5c294',
                                                '0x4ef530','0x4c3a30','0x54aac0','0x4ba680','0x4a1690',
                                                '0x4c3940','0x549430','0x43f720',
                                                '0xb1a2f0','0x422e00','0x5497d0','0x4df790','0x54a250',
                                                '0xa42510','0xa426d0','0xb1a110','0x520290','0x407070',
                                                '0x51be50','0x4cdfd0','0x4c9740','0x404470','0xba9e40',
                                                '0xbb1b10','0xbac6e0','0x54a6c0','0xba9eb0','0x4b4b70','0xbcbdf0',
                                                '0x440150','0xbc9630','0x9852c0','0xbc8210',
                                                '0x43a180','0x56bd10','0x56c1d0','0x56e250',
                                                '0x56c0b0','0xb30c10','0xa97b20','0xa97c80',
                                                '0x51f090','0x4e4be0','0x43fe10','0x56d680','0x56d6d0',
                                                '0x48f720','0x48f550','0xa99ad0','0x422c00',
                                                '0x51d8c0','0x4a8e70','0x4faf50','0x4fa010','0x51cc50','0x51cce0',
                                                '0x441a70','0x43fbb0','0x4bdea0',
                                                '0x56bdb0','0x4df210','0x51daa0','0xa973b0','0xad9bc0','0xa5bd20',
                                                '0x56bd50','0x40f9d0','0xa62e80','0x43f6b0',
                                                '0x996f30','0xa2de50','0xa2db90','0x56e250','0xbc8250','0xbc82a0',
                                                '0xade260','0xa41430','0xa414c0','0xb90910','0xa976a0'}}
        ranges.append(dict(start=f'{start:08X}', end_exclusive=f'{end:08X}', meaning=meaning,
                           sha256=sha256(body).hexdigest(), calls=calls))
    tables = {hex(at): [hex(addr) for addr in struct.unpack_from('<7I', raw, offset(at))]
              for at in (0xB1DFA0,0xB1DFBC)}
    commands = {}
    for i in (10,11,*range(53,63),101,120,122,208,209):
        ptr = struct.unpack_from('<I', raw, offset(0xFB1FA0+4*(i-208)))[0]
        pos = offset(ptr)
        commands[str(i)] = raw[pos:pos+128].decode('utf-16le', 'replace').split(chr(0))[0]
    cues = {}
    for va in (0xEB5684,0xEBA7B0,0xEBA798,0xEBA780,0xEBA76C,0xEBABB0):
        pos = offset(va)
        cues[hex(va)] = raw[pos:pos+48].decode('utf-16le','replace').split(chr(0))[0]
    # 绑定场景、窗口及开场消费者的直接调用，避免只记录资源名而漏掉实际的更新和绘制。
    seen = {site: target for item in ranges for site, target in item['calls'].items()}
    if struct.unpack_from('<5I',raw,offset(0xEB026C)) != (0x997010,0xA2DE20,0xA2DD70,0x990BE0,0xA2E180):
        raise ValueError('需要重新核实邀请窗口虚表')
    for site, target in [(0xA9BAE4,0x951100),(0x992804,0x996F30),(0x996FF8,0xA2DE50),
                         (0xA2DDC0,0xA2DB90),(0xA2DC0E,0xB3CA20),(0xA2DC22,0xB3CB00),
                         (0xA2DC88,0xB3CB00),(0xA2DCA0,0xB3CB00),(0xA2DCA5,0xB3DB10),
                         (0xA2E2EC,0x56E250),(0xA2DAD0,0x4E4BE0),(0x425A51,0xBC82A0),
                         (0x425BAC,0x951100),(0xA23CD5,0x4498C0),(0xA23D0A,0xB2EB90),
                         (0xA23436,0xB3CA20),(0xA23453,0xB3CB00),(0xA2346D,0xB3CB00),
                         (0xA23481,0xB3CB00),(0xA23486,0xB3DB10),(0x425BE5,0xBC8250),
                         (0xA4C955,0xADE260),(0xA54C2A,0xA48C60),(0xA48EB1,0xA477A0),
                         (0x51E1CF,0x51D8C0),(0x51D914,0x4A8E70),(0x4FB115,0x441A70),
                         (0x4FEF25,0x4FAF50),(0x944683,0x51CC50),(0x9446B5,0x51CC50),
                         (0x785678,0x4A8E70),(0x78576A,0x4A8E70),(0x78543F,0x4A8E70),
                         (0x797725,0x51CCE0),(0x79787B,0x4A8E70),(0x7978CD,0x4FAF50),
                         (0x789305,0x4A8E70),(0x7893B5,0x4FAF50),(0x78AC21,0x4A8E70),
                         (0x4CF2B4,0x4EF530),(0x4EF6DD,0x4C3A30),(0x4EF722,0x56BF90),
                         (0x4EF7C6,0x54AAC0),(0x4EF7EE,0xADE260),(0x4EF81B,0x4BA680),
                         (0x4BA692,0x4A1690),(0x4EF83D,0x51F090),(0x4C3F45,0x54AAC0),
                         (0x4C3F55,0x4498C0),(0x4C3F66,0x4C3940),(0x4C3981,0xADE260),
                         (0x4C39DA,0x51F090),(0x550471,0x549430),(0x5494D0,0x43F720),
                         (0x42F6AB,0xB1A2F0),(0xB1A339,0x4DF210),(0xB1A4D9,0x5497D0),
                         (0xB1A549,0x54A250),(0xB1A551,0x5497D0),
                         (0x434D97,0x422E00),(0x422E09,0x4DF210),(0xB1BB59,0x4DF790),
                         (0xB1BB62,0x5497D0),(0xA54433,0xA529B0),(0xA529F7,0x440150),(0xA52DFA,0x56BC80),
                         (0xA52E4F,0x56BF90),(0xA52ED6,0xB1AD30),(0xA52F03,0x56BF90),
                         (0xA52F3B,0xBB1B10),(0xA52F7C,0xBB1B10),(0xA5305F,0xA41F20),
                         (0xA531C3,0xB1A5E0),(0xA5328B,0xBC7400),(0xA53293,0xC5C294),
                         (0xA532BE,0xBC7400),(0xA532C3,0xC5C294),(0xA53394,0x4A2510),
                         (0xA534E8,0x56D680),(0xA5351C,0x56D6D0),(0xA53590,0xA42510),
                         (0xA535A2,0xA426D0),(0xA535DC,0xB1A110),(0xB1C642,0x407070),
                         (0x434F4D,0xB1ACC0),(0x435013,0xB1CF00),(0x435076,0xB1A780),
                         (0xB1D141,0x4DF210),(0xB1D1A9,0x520290),(0xB1D2AE,0x4DF210),
                         (0x4A74D2,0x51BE50),(0x6FECE8,0x4CDFD0),(0x72CB0A,0x4CDFD0),
                         (0x75AA15,0x4CDFD0),(0x4CE0AE,0x4C9740),(0x4C97B3,0x56BF90),
                         (0x4C97D8,0x404470),(0x4C982A,0xBA9E40),(0x4C9852,0xBB1B10),
                         (0x4C9859,0xBAC6E0),(0x4C986D,0x54A6C0),(0x4C9874,0xBA9EB0),
                         (0x4E6D91,0x4B4B70),(0x4B54DE,0x56BF90),(0xBA762C,0xBCBDF0),
                         (0x78ACB6,0x4FAF50),(0x75DB7C,0x4A8E70),(0x75DD1C,0x4FAF50),
                         (0x524FEE,0xADE260),(0x5267E7,0xADABE0),(0x526824,0xAD9230),
                         (0xA477FD,0xADABE0),(0xA4781B,0xAD9230),(0x42FC3C,0xA9EEF0),
                         (0x411686,0xB213C0),(0x429593,0x445410),(0x4295AB,0xB213C0),
                         (0xB21492,0xB1F630),(0xB1F71F,0xB03C90),(0x44405F,0x43FDE0),
                         (0x444074,0x951100),(0x991E9A,0x9A0BF0),(0x9A0CE5,0xA2FA10),
                         (0x42E2EC,0x56C470),(0x42EA40,0x56C470),(0x42E358,0xA30030),
                         (0xA2E71C,0x990880),(0xA2E99A,0xC5B58A),(0xA2E9BD,0xC5BBED),
                         (0x997120,0xA2ED10),(0xA2ED38,0xBB1B10),(0xA2E751,0xBAC6E0),
                         (0xA2E76F,0xBAC6E0),(0xA2ED7D,0x985320),(0xA2EDDD,0x985320),
                         (0xA2EC92,0x92B830),(0xA2EE70,0x5847C0),(0xA2EE0F,0xB2EB90),
                         (0xA2E8DF,0x981ED0),(0x56C518,0x445410),(0x95174E,0xA99AD0),
                         (0xB1BFAF,0xB03C90),(0x56C585,0xB1B9C0),(0xB1C183,0x48F720),
                         (0xB1C3A4,0xA99AD0),(0xB1C3DB,0xA9EEF0),(0xB1C3EE,0xB1C070),
                         (0x42E867,0xB1C2A0),(0x42E874,0x422C00),(0xB1DEC3,0xB1C2A0),
                         (0x42E23A,0x56C0B0),(0x42E824,0x56C0B0),(0x56C11F,0x56E250),
                         (0x56C130,0xB30C10),(0x56C13B,0xB2EB90),(0x56C173,0xA5BD20),
                         (0x56C187,0xA97B20),(0x56C195,0xA97B20),(0x56C1A3,0xA97C80),
                         (0xA30534,0x951100),(0xA2F118,0x56BD10),(0xA2F179,0x951100),
                         (0xA2F20C,0xB3CA20),(0xA2F266,0xB3CA20),(0xA2F3C1,0x56BC80),
                         (0xA2F765,0xB2EB90),(0xA2F7A9,0xB2EB90),(0xA2F676,0x4E4BE0),
                         (0xA9B70A,0xA976A0),(0xA9B776,0x951100),(0xA9B7D9,0x951100),(0x9B44BE,0x56C1D0),
                         (0x426C14,0xBC8210),(0x426C1F,0xBC8210),(0x426D34,0x56BC80),
                         (0x426D5D,0xB2EB90),(0x426D6F,0x951100),(0x426DC0,0xB2EB90),(0x426E18,0xA5BD20),
                         (0x42EA12,0x56BDB0),(0x56BF54,0x4DF210),(0x56C5F1,0x4DF210),
                         (0x56BF62,0xA973B0),(0x4DF3BA,0x51DAA0),(0x4DF4A2,0x51F090),
                         (0x4DF73E,0xB2EB90),(0x4DF754,0xA5BD20),
                         (0xA98489,0xA2EFD0),(0x4ED1E6,0xAD9BC0),
                         (0xA97410,0x56C290),(0xA97917,0x56BF90),(0xA97A9C,0x440150),
                         (0xA97BD7,0xA97720),(0xA99B90,0xBC9630),(0xA99BA2,0xBC9630),
                         (0xA9A458,0x9852C0),(0xA9A4B8,0x5847C0),(0xA9A533,0x5847C0),
                         (0xA9BD39,0x56C290),(0xA9BD73,0x56C290),(0xA9BD86,0x56C1D0),
                         (0xA9BEF7,0xA97720),(0xA9BF4F,0x4401D0),(0xA9BFAA,0xB3CA20),
                         (0xA9BFF5,0xB3CA20),(0xA9C014,0xB3CB00),(0x4186C1,0xBC8210),
                         (0x42E7D5,0xB3CA20),(0x42E7E1,0x40F9D0),(0x42E935,0xB3CA20),
                         (0x42ECE9,0xBC8210),(0x42ECF7,0xBC8210),(0x42ED2B,0x56BD50),
                         (0x42ED60,0xBC8210),(0x42ED6E,0xBC8210),(0x42EDC0,0xB1C2A0),
                         (0xA63A71,0x441A70),(0xA64411,0xA62E80),(0xA632B0,0xB3CA20),
                         (0xA632C4,0xB3CB00),(0xA63449,0xB3CB00),(0xA63461,0xB3CB00),
                         (0xA63473,0x43F6B0),
                         (0x9B4523,0xB2EB90),(0xB1C153,0x51F090),
                         (0xB1DE98,0xB3CA20),(0xB1DE9D,0xB3DB10),
                         *((at,0x4498C0) for at in (0xA47848,0xA47870,0xA47898,0xA478C0))]:
        if seen.get(f'{site:08X}') != hex(target):
            raise ValueError(f'需要重新核实调用 {site:08X}')
    if 0x56BD6E + struct.unpack_from('<i',raw,offset(0x56BD6A))[0] != 0xA97B20:
        raise ValueError('需要重新核实 56BD69 的准备标记刷新跳转')
    for table,index,branch in [(0x4446E8,1,0x443FF5),(0x9946D8,3,0x991E75),(0x526CC4,11,0x5266CB)]:
        if struct.unpack_from('<I', raw, offset(table)+4*index)[0] != branch:
            raise ValueError(f'需要重新核实场景或窗口分派 {table:08X}')
    titles = [int(arg, 16) for _, _, op, arg in cs.disasm_lite(
        raw[offset(0xCF8B10):offset(0xCF8C04)], 0xCF8B10) if op == 'push']
    if titles != list(range(516, 532)):
        raise ValueError('需要重新核实预设房名表')
    form = {hex(at): raw[offset(at):offset(at)+128].decode('utf-16le','replace').split(chr(0))[0]
            for at in (0xD1A584,0xEB6590,0xD13B08)}
    paths = {hex(at): raw[offset(at):offset(at)+72].decode('utf-16le','replace').split(chr(0))[0]
             for at in (0xECB158,0xEC8200)}
    case = raw[offset(0x4EE9A4 + 5)]
    death_update = struct.unpack_from('<I', raw, offset(0x4EE984 + case * 4))[0]
    if death_update != 0x4ED210:
        raise ValueError('需要重新核实死亡状态分派')
    strike = 'Common/CommonEffect/Animation/LastStrikeForKillBoss.ani'
    for site in (0x4C397B, 0x4EF7E8):
        addr = struct.unpack_from('<I', raw, offset(site))[0]
        pos = offset(addr)
        if raw[pos:pos+2*(len(strike)+1)].decode('utf-16le') != strike + chr(0):
            raise ValueError('需要重新核实决斗场和领主最后一击的 ANI')
    if raw[offset(0x4EF7BD):offset(0x4EF7C6)].hex() != '6a016a1e6870170000':
        raise ValueError('需要重新核实决斗场慢动作参数')
    for table in (0xDF087C,0xDF1044,0xDF1844,0xDF2044,0xDF2844,0xDF304C,0xDF389C):
        if struct.unpack_from('<I', raw, offset(table + 0x70C))[0] != 0x4DE950:
            raise ValueError(f'需要重新核实死亡上报 {table:08X}')
        if struct.unpack_from('<II',raw,offset(table+0x700)) != (0x7A7E40,0x7A7E50):
            raise ValueError(f'需要重新核实席位读写 {table:08X}')
        if struct.unpack_from('<II',raw,offset(table+0x1CC)) != (0x4DB2B0,0x43E3F0):
            raise ValueError(f'需要重新核实角色组号 {table:08X}')
        if struct.unpack_from('<I',raw,offset(table+0x600))[0] not in (0x7A7D10,0x7AA2B0):
            raise ValueError(f'需要重新核实休息动作 {table:08X}')
        hp = {0xDF087C: 0x4EF530, 0xDF304C: 0x72C3D0}.get(table, 0x4CF2A0)
        for slot, target in ((0x410,hp),(0x210,0x43E430),(0x2F4,0x7A7030),
                             (0x6D8,0x7A7E00),(0x6DC,0x7A7E10),(0x1C,0x4A7300),(0x240,0x7A6D50),(0x244,0x7A6D60),(0x400,0x7A6D30),
                             (0x41C,0x7A6DA0),(0x420,0x7A6DB0),(0x51C,0x7A6F80),(0x520,0x4C2BD0),(0x55C,0x4BAE30)):
            if struct.unpack_from('<I',raw,offset(table+slot))[0] != target:
                raise ValueError(f'需要重新核实角色组号和显示 {table:08X}+{slot:X}')
    for base, targets in ((0x56BF70,(0x56BF17,0x56BF22,0x56BF2E)),
                          (0x56C618,(0x56C5B1,0x56C5BF,0x56C5CB))):
        if struct.unpack_from('<3I',raw,offset(base)) != targets:
            raise ValueError(f'需要重新核实个人和红蓝队分派 {base:08X}')
    for base,branch in ((0x56BF70,0x56BF3A),(0x56C618,0x56C5D7)):
        if struct.unpack_from('<II',raw,offset(base)+3*4) != (branch,branch):
            raise ValueError(f'需要重新核实观察席分派 {base:08X}')
    # 同时约束组号、预载顺序、绘制参数和字体通道，防止仅凭资源名称选图或把颜色当作 ARGB。
    for at, target in ((0xDF1844+0x190,0x4CDFD0),(0xDF2044+0x190,0x4CDFD0),(0xDF2844+0x190,0x6FEC80),
                       (0xDF304C+0x190,0x72CAF0),(0xDF389C+0x190,0x75A960),
                       (0xEE4994+0x54,0xB97D60),(0xEE5E9C+4,0xBA74C0)):
        if struct.unpack_from('<I',raw,offset(at))[0] != target:
            raise ValueError(f'需要重新核实角色或字体绘制虚表 {at:08X}')
    preload = []
    for _,_,op,arg in cs.disasm_lite(raw[offset(0x4404E8):offset(0x4407E0)],0x4404E8):
        if op == 'push':
            pos = offset(int(arg,16))
        elif op == 'call' and arg == '0xbb1e90':
            preload.append(raw[pos:pos+96].decode('utf-16le','replace').split(chr(0))[0])
    for i, name in ((3,'Base'),(0x1C,'PVP'),(0x26,'PVP_RankSmall'),(0x27,'PVP_RankSmallGlow'),
                    (0x2E,'PVP_OnGameNet')):
        if preload[i] != 'Sprite/Interface/' + name + '.img':
            raise ValueError(f'需要重新核实 PVP 图像预载顺序 {i:X}')
    for addr, value in ((0xA52D4D,39),(0xA52D52,484),(0xA52D71,324),(0xA52D76,4),(0xA52D7B,164),
                        (0xA52F9E,150),(0xA53285,0x42F20000),(0xA532B8,0x42F20000),(0xA4C550,88)):
        if struct.unpack_from('<I',raw,offset(addr))[0] != value:
            raise ValueError(f'需要重新核实决斗场血条参数 {addr:08X}')
    if (raw[offset(0x4C984C):offset(0x4C9852)].hex() != '83c627566a1c' or
            raw[offset(0x4C9865):offset(0x4C986D)].hex() != '83c1eb5183c2c152'):
        raise ValueError('需要重新核实阵营光圈帧号与脚下偏移')
    for red,blue in ((0x4B5000,0x4B4FF6),(0x4B554E,0x4B5545),(0x4B5A97,0x4B5A8E)):
        if [struct.unpack_from('<I',raw,offset(at))[0] for at in (red,blue)] != [0xFF0014FF,0xFFFFAF00]:
            raise ValueError('需要重新核实阵营文字颜色')
    observer_frame = struct.unpack_from('<i',raw,offset(0x106944C))[0]
    if observer_frame != 11:
        raise ValueError('需要重新核实房间观察席图标')
    ready_handler = struct.unpack_from('<I', raw, offset(0x41FFF0 + 4 * raw[offset(0x4202B8 + 56 - 1)]))[0]
    side_frames = struct.unpack_from('<15i', raw, offset(0x1069430))
    if ready_handler != 0x4186AC or side_frames != (12,8,8,13,9,9,15,11,11,76,77,77,15,11,11):
        raise ValueError('需要重新核实准备应答和选队帧表')
    host_notice = struct.unpack_from('<BI', raw, offset(0x56C136))
    if host_notice != (0x68,1607):
        raise ValueError('需要重新核实房主交接提示')
    walkout = [struct.unpack_from('<I',raw,offset(0x43880C)+4*raw[offset(0x438818)+i])[0] for i in range(4)]
    notices = [struct.unpack_from('<I',raw,offset(at)+1)[0] for at in (0x426D58,0x426D79,0x426DBB,0x426DDD)]
    if (jumps['10'] != '00426C02' or walkout != [0x426C5A]*2+[0x426D1E]*2 or notices != [635,636,637,638]
            or raw[offset(0xA976D0):offset(0xA976D6)] != bytes.fromhex('81c1e6000000')):
        raise ValueError('需要重新核实请出通知分派、词条及席位宽度')
    return dict(sha256=digest, host_notice=host_notice[1], walkout_notices=notices, death_update=hex(death_update), pub_maps=paths, room_form=form, room_titles=titles,
                ready_handler=hex(ready_handler), side_frames=side_frames, observer_frame=observer_frame,
                commands=commands, notifications=jumps, lives=tables,
                channel_frames=[struct.unpack_from('<4i',raw,offset(0xEB8FD0)+16*i) for i in range(10)],
                seat_origin_step=struct.unpack_from('<3i',raw,offset(0x106946C)),
                result_y=struct.unpack_from('<9i',raw,offset(0xEC0294)), audio=cues, ranges=ranges)


if __name__ == '__main__':
    print(json.dumps(evidence(), ensure_ascii=False, indent=2))

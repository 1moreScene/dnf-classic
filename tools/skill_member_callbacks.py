"""按真实受体和时点核对主表 B 组。这里只生成审查记录，不生成运行时分派。"""
import hashlib
import re

from skill_capabilities import ROOT, require

# 固定原登记名、参数、返回、分支、调用点与取名来源，允许 Rust 定位随实现移动。
SIGNATURE = "9bc3667ca55029942f5e001626ba3b79c713c4b008afec711175b93b218a4b69"
GROUPS = (
    ((1, 79, 97, 122, 134), "请求、退出和进入",
     "StateRequestQueue 保留待发与已发。05h 经 receive_state_entry 分派。B1、B79 读取整数，B134 和 B97 分别在进入和进入后，B122 处理旧状态退出。未共用一个返回值。"),
    ((2, 35, 36), "投掷",
     "Casting 分开蓄气、发射及两段时长。动作选择不证明 changeTrhowState 的布尔返回。"),
    ((3, 21, 41), "物品",
     "拾取目标、拾取动作、道具可用性分开检查。Loot 的位置和阻挡检查不能代替物品使用条件。"),
    ((4, 61, 80, 81), "装载",
     "load_job_in_mode、load_skill_instances 和 jump_frames 对应职业、实例与动作资源。未见通用的脚本创建及效果索引初始化顺序。"),
    ((5, 67, 166, 168, 182), "绘制",
     "ActorView、FollowingEffect 与 draw_attachment 依照现有层次消费。角色准备与附层绘制的整数返回、附加实例的可绘制判断分别保留。"),
    ((6, 7, 240, 241), "职业界面及外观",
     "职业 HUD 和 AppearanceMotion 分属界面与外观。虚拟人物的六个实参不包含技能角色受体，未接入角色更新。"),
    ((8, 78, 144, 146), "输入和发动",
     "flushCommandEnable 在重建允许位前执行。取消权限、指令封印、匹配与 checkExecutableSkill 分开，匹配可记录优惠。沿用上挑、盖波加之拳、C4 和近战各职业分派。"),
    ((9, 12, 14, 15, 16, 20, 24, 25, 30, 31, 32, 33, 34, 77), "选择与安装动作",
     "A727 至 A745 由 CHR、ActionMotion 和职业组号选择。setCurrentAnimation 安装后才使用当前边界，未见脚本覆盖全部动作。"),
    ((10, 11, 18, 27, 28, 29, 69), "连段、冲刺和跳跃",
     "A750 至 A752 对照连段窗口、表长和滑动停止帧。跳跃上升、下降、落地分段读 JumpFrames。帧号与折速后时长分开。"),
    ((13, 22, 23, 167), "免疫与倍率",
     "DefenseContext 和 DamageRules 对照防御和倍率。模块浮点值、角色免疫类型与整数倍率、附加效果整数倍率未证明可相互替换。"),
    ((17, 19, 26), "安装攻击资料",
     "普通攻击按段，跳跃和冲刺按动作安装 ATK。保留安装顺序和装备修正，不从脚本返回共享的可写引用。"),
    ((37, 40, 83, 236), "缺同版触发依据",
     "未定位 B37 攻击转换、B40 骑乘、B83 觉醒技能回收、B236 指定技能退款的同版条件和通知。转职重置 SP 未借用退款签名。"),
    ((38, 39, 89, 91, 125), "状态和碰撞条件",
     "破招、后跳、镜头基点、强制命中及碰撞许可各有独立消费者。attempt_hit 仍检查双方条件，不以单个布尔开关跳过结算。"),
    ((42, 49, 52, 53, 54, 55, 56, 57, 58, 59, 128), "窗口和鼠标",
     "窗口焦点、弹窗开闭与鼠标分派由 Scene 等处理。带坐标的角色事件、无参按键边沿、状态右键与持续按住不互换。"),
    ((43, 44, 45, 93, 105, 107), "攻击者三阶段",
     "13h 的 AttackerBefore、Attacker、AttackerAfter 分别对应 B45、B44、B43 的时点。状态 B107、B105、B93 无返回，角色三项读取整数。没有把时点一致当作返回语义一致。"),
    ((46, 47, 95, 109, 116), "受击与攻击被动",
     "TargetBefore、Target、TargetAfter 对照 B109、B116、B95。B47 仅传角色，B46 另查攻击被动且取布尔。接触框和 STUCK 仍由实际通知决定。"),
    ((48, 110, 154), "效果消息",
     "SkillEffectPacket 在角色、状态和物件按实际载荷解码。C4 的目标选择、接收与提前到达处理不能推广到任意 stBinaryData。"),
    ((50, 112, 118, 147, 155, 156), "创建和销毁",
     "spawn_registered 及 collect_objects 处理登记和回收。其他对象销毁通知区别于物件自身的 destroy_po，房间切换另查保留条件。"),
    ((51, 62, 63, 72, 73, 141, 180), "房间和副本",
     "leave_room_objects、clear_object_effects 及职业过房规则分别处理。B73 读取整数，B141 遍历已登记状态且无返回，B180 是附加状态自身的入图时点。"),
    ((60, 234, 235), "学习",
     "SkillShop 和 prepare_with_allowance 区分预览与实际交易。B234、B235 同签名但从 006D291C、00906DA0 分别调用。"),
    ((64, 84, 85, 139), "技能使用",
     "try_use_skill 与 receive_skill_use 分开发动和接收。B85、B84 前后各取布尔。B64 被动通知与 B139 遍历状态均无返回，未证实遍历次序。"),
    ((65, 66), "声音",
     "冲刺攻击与移动分别按原有播放时点和停止组处理。未用播放句柄推定 B65 整数结果。"),
    ((68, 169, 174, 175, 179, 181, 183), "附加状态生命周期",
     "Appendages 和 Modifier 分开建立、推进、来源销毁、有效期结束和实际移除。B181 保留原名 onVaildTimeEnd。未给常驻项虚构计时器。"),
    ((70, 71, 120, 130, 132), "逐帧、结束和控制端",
     "角色与物件分别推进。onProc_GaebolgPunch 和 onProcCon_GaebolgPunch 保留控制权差异。近战动作结束按职业查表。未以逐帧回调模拟被动技能的布尔返回。"),
    ((74, 75, 76), "生命、魔力和异常",
     "HpState、MpState 与 ActiveStatusPacket 区分控制端请求、远端接收和状态安装。请求是否发出不等同于最终赋值。"),
    ((82, 142), "冷却",
     "开场、技能使用、负一锁定各有时钟规则。B82 角色与 B142 遍历状态参数相近，未发现 60 对每个状态调用并合并整数结果的依据。"),
    ((86, 87, 114, 148, 149), "命中特效、方向和暴击",
     "HitEffect、HitDirectionContext 和 CriticalHitContext 依次对照各自消费者。状态和物件有不同来源，不支持据此改写动态文件名。"),
    ((98, 99, 100, 101, 102, 103), "脚本遍历",
     "callBackAllObject 第三个实参依次为默认、21h、11h、111h、01h、211h。六个受体分支及布尔返回只作脚本依据，不改变 60 场景遍历顺序。"),
    ((123, 127, 158, 176, 178), "进入帧与标志",
     "B123 是整数帧号通知。A664、A665 对应实例 +164 的标志缓存，不能从进入帧推导 B127、B158、B176、B178 的布尔结果。父对象与来源对象分开。"),
    ((136, 159), "定时事件",
     "B48AA0、B48940 对照 TimedEvents 的入队和按序交付。状态与物件各管回调内容。按编号停止、重入及布尔返回未全部证实。"),
    ((150, 151, 152, 153), "被动对象命中",
     "B150、B151 均传 CNSquirrelPassiveObject，分别按固定名与模板查找。B152 传 CNRDPassiveObject，B153 传脚本派生对象。四项均读整数。60 的 contact_modifiers 只在攻击前后执行，命中中段的独立拳仍按目标控制权分派。"),
    ((157, 160, 161, 162, 163), "被动对象动作",
     "创建参数由具体包和工厂读取。advance_on_map、request_action 与 install_motion 分开处理推进、结束和换动作。重置和脚本数据缓冲未合并。"),
    ((164, 165), "脚本注册",
     "CNSquirrelAppendage 固定名 AddEffect 与 AddFunctionName 只作绑定依据，未建立全局字符串分派表。"),
    ((170, 171, 172, 173, 177), "附加状态通知",
     "攻击、受击分别沿 body_attack_appendages、receive_hit_appendages 追踪。B170 对照应用伤害，B177 对照赋值。B172 仅见实际状态变更消费者，未证实所有附加项遍历。"),
    ((184, 185, 186), "光环",
     "CNAuraChangeStatusMaster 分开判断范围与成员进出。advance_selected 和 reset_members 维护已有成员，不重复发送启用。"),
    ((237, 238, 239), "准星",
     "4F6022、4F0D40、882020 对照职业基础动作、控制端构造和逐轴移动许可。未假设脚本可以取回动画或覆盖判定。"),
)


def check_callers():
    """检查重构后的真实业务调用依然存在。调用位置检查不替代 13h 顺序和返回测试。"""
    game = ROOT / "crates/game/src"
    for file, calls in (
        ("combat/hit_receive.rs", ("HitCallback::dispatch",)),
        ("combat/character_hit.rs", ("callback.attack_modifier_phase", "object.contact_modifiers")),
        ("dungeon/battle/hit.rs", ("callback.attack_modifier_phase", ".contact_modifiers")),
        ("character/skill_availability.rs", ("self.flushCommandEnable",)),
        ("jobs/player/update.rs", (".GetAttackCancelStartFrame",)),
        ("jobs/priest/monk/basic_attack/mod.rs", (".GetAttackCancelStartFrameSize",)),
        ("jobs/gunner/common/slide/mod.rs", (".GetDashAttackSlideStopFrame",)),
        ("jobs/gunner/launcher/satellite/mod.rs", ("r.AddAimPointMark",)),
        ("character/target_cursor.rs", ("mark.step", "mark.attach")),
    ):
        code = re.sub(r"//[^\n]*", "", (game / file).read_text())
        for call in calls:
            require(re.search(re.escape(call) + r"\s*\(", code), (file, call))


def callback_review(rows):
    """与主表一一对应，分别保留职业、脚本适配及尚未定位的调用。"""
    rows = [r for r in rows if r["分类"] == "回调"]
    require([r["编号"] for r in rows] == [f"B{i}" for i in range(1, 242)], "回调原编号或顺序变化")
    data = "\n".join("\t".join([*list(r.values())[:10], r["0627调用点"], r["0627定位依据"]]) for r in rows)
    require(hashlib.sha256(data.encode()).hexdigest() == SIGNATURE, "回调签名、查名方式或地址变化")
    avenger = tuple(i for i, r in enumerate(rows, 1) if r["参数类型或声明"].startswith("(CNAvenger"))
    groups = (*GROUPS, (avenger, "后期职业",
              "前 25 个为状态等入口，B187 至 B233 为职业回调。60 未开放该受体，不能用 IRDSQRCharacter 的同名回调填充。B217、B232 还缺骑乘和觉醒回收的对应触发。"))
    covered = [i for ids, _, _ in groups for i in ids]
    require(sorted(covered) == list(range(1, 242)) and len(avenger) == 72, "回调分组重叠或遗漏")
    require([r["编号"] for r in rows if r["Rust对照"] == "脚本适配"] ==
            [f"B{i}" for i in (*range(98, 104), 164, 165)], "脚本分支变化")
    require([r["编号"] for r in rows if r["Rust对照"] == "待核实"] ==
            ["B37", "B40", "B83", "B217", "B232", "B236"], "请重新核实缺少的触发条件")
    check_callers()
    lines = ["", "## 回调与事件分发", "",
             "主表的 241 个 B 调用点与成员登记分开。按第一实参分出 72 个 CNAvenger 调用，另有 8 个脚本遍历或注册调用。"
             "余下 161 个按 60 现有业务入口对照，含 4 个缺同版触发依据的调用。点击编号可查签名、分支、返回读取与 Rust 位置。"
             "有对应阶段只说明能追到具体消费者，不证明 60 有同样的脚本调用或返回约定。", "",
             "| 受体或阶段 | 调用点 | 60 入口与边界 |", "|---|---|---|"]
    for ids, name, note in groups:
        links = " ".join(f"[B{i}](index.html#B{i})" for i in ids)
        lines.append(f"| {name} | {links} | {note} |")
    return lines

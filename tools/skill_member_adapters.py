"""逐条核对 0627 的脚本适配登记及后期职业的签名和目标，分开记录 60 的适用边界。"""
from collections import Counter, defaultdict
import re

from skill_capabilities import require


def expand(groups):
    """按原登记展开已审查的同类操作，不允许以方法名覆盖重载。"""
    entries = {}
    for ids, note in groups:
        for index in ids:
            require(index not in entries, f"A{index} 跨组重复")
            entries[index] = note
    return entries


# 参见 docs/pvf-script/priest-learning.md。保留第五列数据和实际职业入口的区别。
UNSHARED = expand([
    ((824,), "发射器创建目标不同，不能从 60 的 PTL 解析推导该角色的实例所有权。"),
    ((829, 830), "影子层与当前帧绘制未见该职业投影规则。"),
    ((847, 850), "速度信息和停止请求各有独立入口，未见该职业状态门。"),
    ((858,), "技能脚本数据不能从静态列直接推导索引。"),
    ((867,), "状态参数和发送时机不直接套用角色 05h。"),
    ((883, 884), "脚本临时整数向量与状态请求所持参数分离。"),
    ((930,), "抓取目标引用没有该职业确认与释放链。"),
    ((932, 933), "霸体设置、撤销不能直接套用普通动作属性。"),
    ((934, 935, 936, 979), "相机滚动、终止与定位缺该职业触发流程。"),
    (range(937, 954), "动作索引依赖该职业的 CHR 和动作表，不能借普通圣职者动作补齐。"),
    ((956, 967), "跳跃和默认攻击信息的来源、附加索引不通用。"),
    (range(957, 963), "跳跃、取消窗口和滑行帧均需该职业动作配置。"),
    ((970, 971), "后跳状态与本角色身份检查没有该职业的有效受体。"),
    (range(972, 978), "被动攻击、加成与倍率缺该职业参数读取、结算和清理链。"),
    ((980, 981, 985), "脚本变量区分缺省、命名和静态所有权，未见 60 该职业实例。"),
    ((983, 984, 986), "脚本状态、被动对象与附加登记表缺该职业加载分派。"),
])

ADAPTERS = expand([
    ((127, 128, 508, 509), "无参取默认表，字符串取命名表。对象和附加各自持有强类型状态，未建立 VM 表。"),
    ((413,), "脚本游标长度无独立消费者。报文长度由具体协议编码后计算。"),
    (range(414, 419), "脚本缓冲追加值。60 的写入宽度由协议逐字段定义，不引入跨技能共享游标。"),
    (range(419, 424), "脚本缓冲读值。60 在具体包的解码器中检查余量与截断，未推断 VM 越界返回。"),
    (range(425, 430), "整数向量的下标、追加及清空属于脚本实例。05h 的参数由每个请求单独持有。"),
    ((*range(430, 437), 446), "脚本对象向量涉及身份、次序与移除，不能用世界容器位置代替引用。"),
    (range(437, 441), "脚本动画向量不等同于动作缓存、附层号和可销毁附层列表。"),
    (range(441, 444), "脚本计时向量与单个 CNTimer 的时间推进为不同职责。"),
    ((444, 445), "命名动画及粒子缓存没有同版的按键复用和释放约定。"),
    ((447, 448), "附加命名表的存活性不由来源 Key 或能力类别决定。"),
    (range(449, 452), "脚本 ct 向量的所有权未定位，不用 IntervalTimer 的事件队列替代。"),
    ((*range(452, 455), *range(458, 461)), "脚本布尔、整数和浮点槽分别检查读写签名。Rust 直接持有具名字段。"),
    ((455, 461, 462, 463), "脚本对象槽可按碰撞、活动类型读取，不能将 Rust 对象标识当指针。"),
    ((456, 457), "脚本附加引用未见与来源卸载和换房相同的引用保活规则。"),
    ((464, 465), "脚本动画指针独立于 Rust 共享片段和可变播放实例。"),
    ((466, 604), "脚本裸指针释放不等于移除已发射粒子，所有者离场由持有容器处理。"),
    ((486,), "按字符串登记回调，无同版 VM 函数表。战斗回调在具名阶段分派。"),
    ((518, 519), "按字符串建立或取回脚本光环，Rust 来源与类别不能证明脚本名称解析。"),
    ((594, 672, 673), "脚本整数向量与已复制的状态参数分离，未证实跨次调用共用的临时表。"),
    ((679,), "71ABAC 读取附加区长度。当前由每个类型的包从空缓冲开始，无脚本 StartWrite。"),
    ((680,), "5E0940 规范化布尔写单字节，仅核对具体协议字段，未移植 VM 写游标。"),
    ((681,), "附加区保留单精度位模式，不从整数列的值推断通用浮点写入。"),
    ((682,), "6E5E23 至 6E5EBB 写排除数量和身份字，不能统一拓宽至状态参数的双字。"),
    ((683,), "66BB36 前的锁定数据分次写低字节，不等同于连续布尔。"),
    ((684,), "1Ah、15h 的双字内容由对象和装备字段确定，不暴露通用任意包构造器。"),
    ((719,), "脚本按整数取活动对象未定位该整数的身份域，不能以网络编号或列表位置替代。"),
    ((794, 795), "脚本遍历回调的二参、三参分别保留。未证实遍历中新增删除的顺序。"),
    ((796, 797, 798, 800), "脚本文件、状态、被动对象和附加的注册需脚本宿主。60 原生业务按类别直接分派。"),
    ((799,), "脚本静态表的作用域与角色技能实例不同，不引入进程级可变状态。"),
])


def target(row):
    """只取登记传入函数，不把登记辅助、闭包地址或去前缀后的名字当作目标。"""
    found = re.search(r"传入 ([0-9A-Fa-f]{8})", row["0627定位依据"])
    require(found is not None, row["编号"])
    return found[1]


def signature(row):
    """按参数数量、类型、返回读取、形式与条件分支复核每个候选。"""
    # 仅 A954、A955 另有去前缀冲突提示。它与 A744、A745 共享登记形式，冲突提示原样留在输出。
    form = row["登记或调用形式"].removesuffix(" · 去前缀重名")
    return (row["显式参数个数"], row["参数类型或声明"], row["返回读取"], form, row["分支条件"])


def review_adapters(rows):
    """同目标只在 0627 成立。独立保留每个版本的适用受体和缺口。"""
    methods = {int(r["编号"][1:]): r for r in rows if r["分类"] == "成员方法"}
    skipped = {i for i, r in methods.items() if r["Rust对照"] == "脚本适配"
               and r["所属或触发范围"] != "CNAvenger"}
    require(skipped == ADAPTERS.keys(), f"脚本适配差集 {skipped ^ ADAPTERS.keys()}")
    result = {i: ("脚本适配", "", "", "无对应 VM 入口", note) for i, note in ADAPTERS.items()}
    by_target = defaultdict(list)
    for row in methods.values():
        if row["所属或触发范围"] == "IRDSQRCharacter":
            by_target[target(row)].append(row)
    later = {i for i, row in methods.items() if row["所属或触发范围"] == "CNAvenger"}
    require(later == set(range(810, 987)), "复仇者原登记范围变化")
    unshared, counts = set(), Counter()
    for i in sorted(later):
        row = methods[i]
        group = by_target[target(row)]
        matches = [r["编号"] for r in group if signature(row) == signature(r)]
        counts[len(group), len(matches)] += 1
        if not group:
            unshared.add(i)
            detail = "IRDSQRCharacter 未登记同目标。" + UNSHARED[i]
        else:
            detail = "0627 与 " + "、".join(matches) + " 同目标同签名。"
            other = [r["编号"] for r in group if r["编号"] not in matches]
            if other:
                detail += "另有同目标异签名 " + "、".join(other) + "。"
        result[i] = ("后期职业", "", "", "不推定全局等价", detail + "60 未证实此职业受体。")
    require(unshared == UNSHARED.keys() and len(UNSHARED) == 55, "复仇者独立目标差集")
    require(counts == {(1, 1): 116, (2, 2): 4, (2, 1): 2, (0, 0): 55}, str(counts))
    return result

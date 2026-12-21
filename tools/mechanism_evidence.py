"""核验普通机关、精灵、地面物品与 CNZealot 的同版构造表和函数指纹。"""
import argparse
import json
import struct
from breakable_evidence import OUTPUT as BASE, digest, load_pe, ROOT

OUTPUT = BASE.with_name("mechanism-exe.json")
RANGES = [
    (0x60B400, 0x60B464, "CNStarfishEgg 构造与虚表"),
    (0xDA4794, 0xDA4B24, "蛋的移除、更新、受击和扣血入口"),
    (0x630F50, 0x631482, "蛋的音效、耐久、倒计时、生成怪物和黏液"),
    (0x4FAB70, 0x4FAF42, "16h 怪物创建字段和参数块"),
    (0x945597, 0x9459A1, "16h 接收与跳跃动作筛选"),
    (0xE1F1F4, 0xE1F1FC, "CNStarFish 虚表的浮空类型入口"),
    (0x43E430, 0x43E437, "读取浮空类型"),
    (0x4A5D00, 0x4A5D3C, "出生坐标写入三轴"),
    (0xBC3DC0, 0xBC3E81, "暂停计时和恢复计时"),
    (0x500BB0, 0x500D19, "生成怪物的动作参数保存与三轴运动"),
    (0x60ABD0, 0x60AD50, "沼泽与 CNStarFishEggRequid 构造"),
    (0xDA2644, 0xDA2A14, "黏液更新与排除类型的虚表入口"),
    (0x631490, 0x6315FF, "足迹、队伍、异常槽与 CNStarFish 类型排除"),
    (0x7C2FC6, 0x7C2FE3, "怪物工厂 201 至 272 的两级分派"),
    (0x7C8AF4, 0x7C8B98, "怪物构造分派表"),
    (0x7C31C3, 0x7C32B3, "250 至 253 的构造入口"),
    (0x7B94C0, 0x7B9740, "CNStarFish 基类和三个派生类"),
    (0x632080, 0x632829, "沼泽足迹、挂接移除和消失动作"),
    (0x835830, 0x835A78, "暗之传教士槽 3、施法与创建"),
    (0x4FA8F0, 0x4FAA32, "发射者坐标、方向与静止创建"),
    (0x43EE00, 0x43EE2A, "沿父对象取得根创建者"),
    (0x5F3CC0, 0x5F3E00, "CNTombStoneRain 与 CNTombStone 构造"),
    (0x648B40, 0x648C67, "墓碑附层、音效、震屏与销毁"),
    (0x648C70, 0x648FAC, "墓碑攻击与诅咒四项参数"),
    (0x649000, 0x6490D3, "读取雨区范围、持续时间、每秒数量"),
    (0x6490E0, 0x649276, "三角数、方向及深度比例"),
    (0x649280, 0x64946C, "按时生成墓碑、通行判定和雨区回收"),
    (0x102A11C, 0x102A124, "横向和纵深倍率"),
    (0x510BE0, 0x510C68, "怪物两个条件的初值"),
    (0x5116C5, 0x5116D7, "视野字段"),
    (0x51E202, 0x51E21F, "对象更新后按秒发送"),
    (0x51CF90, 0x51D10B, "22h 发送及列表终止"),
    (0x946185, 0x9461AB, "22h 接收分派"),
    (0x51D110, 0x51D221, "CNRDObjectManager::receiveMonsterAICondition"),
    (0x50ED70, 0x50EDFF, "半血及同队数量比较"),
    (0x50C3F0, 0x50C550, "同队怪物计数"),
    (0x501ED0, 0x501F9D, "视野与保持距离"),
    (0xD263B8, 0xD263C0, "视野倍率"),
    (0x7AB290, 0x7AB39D, "CNAIMonster 朝向过滤"),
    (0x571010, 0x5710A8, "队伍人数"),
    (0x500DD0, 0x500E16, "条件撤销、字段写回与重新应用"),
    (0x5151A0, 0x515220, "概率除法"),
    (0x4AE1F0, 0x4AE260, "概率乘法"),
    (0x835730, 0x835A78, "传教士命中和状态入口"),
    (0x906D0E, 0x906D44, "MOB 掉落偏移两个整数"),
    (0x5118E3, 0x5118FB, "两轴偏移的实际复制"),
    (0x7C8932, 0x7C89A0, "CNAIMonster 分派"),
    (0x7ACF30, 0x7ACF70, "CNAIMonster 虚表"),
    (0xDF4F18, 0xDF4F1C, "CNAIMonster 掉落入口"),
    (0x7AB9E0, 0x7ABA91, "掉落前平移和调用后还原"),
    (0x90515A, 0x905184, "攻击距离修正标签"),
    (0x51189B, 0x5118B7, "距离修正写入怪物"),
    (0x905223, 0x905370, "攻击种类的内外框读取顺序"),
    (0x504E30, 0x5051F0, "攻击范围朝向、内框与目标宽度"),
    (0x8ADB20, 0x8ADB39, "地下城列表反查编号"),
    (0x495F12, 0x495F2D, "地下城编号写入"),
    (0x4BA8C6, 0x4BA94B, "地下城选择地表"),
    (0x4BAB70, 0x4BACDC, "地表选择粒子"),
    (0x44ED64, 0x44ED82, "移动尘土"),
    (0x44F25E, 0x44F27C, "移动气泡"),
    (0x44F3B5, 0x44F3D3, "移动雪花"),
    (0x501A10, 0x501A99, "边界与移动方向"),
    (0x505E20, 0x5063AC, "目标移动与通行分支"),
    (0x508EB8, 0x508F01, "行动分派"),
    (0x5090CD, 0x5090FC, "行动退出"),
    (0x6CB7A0, 0x6CBB30, "爆炸和地面附件"),
    (0x6B77B0, 0x6B7A86, "地面火焰"),
    (0x61677E, 0x6167B0, "地面火焰派生参数"),
    (0x6CBD8B, 0x6CBEE2, "预警结束与继承方向"),
    (0x4FAA40, 0x4FAB70, "预警创建"),
    (0x495F60, 0x495FA6, "DGN 最低入场等级和基准等级写入不同字段"),
    (0x8AB7F3, 0x8AB902, "读取两个等级标签"),
    (0x4A2050, 0x4A2275, "落地后的物品选点和重试"),
    (0x4A61A0, 0x4A6490, "地图位置搜索"),
    (0x4905E0, 0x490870, "图块通行消费者"),
    (0x539A70, 0x539B20, "发言气泡入口"),
    (0x50B716, 0x50B858, "启用槽、候选收集和最终等概率选择"),
    (0x505800, 0x505AC0, "攻击种类和随机判定"),
    (0x7C3457, 0x7C354C, "载具构造分派"),
    (0x7B9D60, 0x7BA000, "载具派生构造"),
    (0x831140, 0x831650, "载具朝向、行动、激光和投掷"),
    (0x831650, 0x832B30, "准备动作、移动、发射帧和销毁"),
    (0x832B30, 0x8332C0, "信徒的行动、牺牲条件和派生入口"),
    (0x8332C0, 0x833990, "狂暴、飞刀与牺牲后的召唤参数"),
    (0x833990, 0x834080, "命中、屏障和施法属性"),
    (0x834160, 0x834970, "信徒状态、召唤与维修"),
    (0x834970, 0x835740, "维修目标筛选、帧回调与派生决策"),
    (0x605550, 0x6055E0, "投石车的落地派生物"),
    (0x6165D8, 0x616655, "投石车的子对象和等级"),
    (0x6CBB40, 0x6CBCBC, "激光段、清除命中历史和退出"),
    (0x4ACBBA, 0x4ACBF3, "主体高度读入"),
    (0xAE31C0, 0xAE31F2, "ACT 首帧"),
    (0xAD61F0, 0xAD6380, "裁剪边和缩放"),
    (0x42CF43, 0x42D05C, "死亡通知物品序列"),
    (0x511230, 0x5113B0, "怪物物品随机种子和初始位置"),
    (0x61C550, 0x61C825, "草被移除后的物品释放"),
    (0x62063C, 0x620777, "MAP 物品散射"),
    (0x4A1D80, 0x4A2050, "物品初速度、重力、旋转、落地"),
    (0x93D260, 0x93D48D, "粒子运动"),
    (0x60DFF0, 0x60E5C0, "精灵派生构造"),
    (0x6359C0, 0x635F80, "恢复量和保护时长"),
    (0x6360E0, 0x636440, "精灵初始动作、组队选择"),
    (0x636440, 0x636820, "三种恢复和霸体"),
    (0x636E40, 0x637840, "七种吸收回调与状态表"),
    (0x638590, 0x638780, "吸收后移除"),
    (0x639220, 0x6394B0, "CNFountain"),
    (0x62F350, 0x62F565, "骨堆、朝向和移动创建"),
    (0x623150, 0x6235C0, "钟的筛选、响铃与破坏"),
    (0x7C2F90, 0x7C2FE3, "MOB 编号分派"),
    (0x7C5F20, 0x7C6030, "四个传教士派生构造调用"),
    (0x7C6EC0, 0x7C6F10, "CNCraxy 派生构造调用"),
    (0x7C72A0, 0x7C72F0, "CNFather 派生构造调用"),
    (0x7C7480, 0x7C75E0, "传教士派生构造重复入口"),
    (0x7C7E20, 0x7C7E60, "CNRaxy_A 派生构造调用"),
    (0x7C8540, 0x7C85C0, "CNFather 与 CNPope 派生构造调用"),
    (0xC5BBED, 0xC5BC1F, "逐字比较龙头朝向"),
    (0xDB8EC0, 0xDB8ECA, "Left 字面量"),
    (0x7C8AF4, 0x7C8B98, "MOB 跳转表"),
    (0x7C32B3, 0x7C3457, "260 至 266"),
    (0x7B9840, 0x7B9D50, "CNZealot 派生构造"),
    (0x834080, 0x834160, "钟声进入和退出"),
    (0x501050, 0x501099, "写入目的地和起点"),
    (0x5009D0, 0x5009FE, "行动状态切换"),
    (0x507A40, 0x507A84, "登记时间"),
    (0x832DF0, 0x832E27, "五秒内拒绝切换"),
    (0x834940, 0x834962, "退出行动恢复"),
    (0x509027, 0x5090CD, "方向与近轴判定"),
    (0x4FC970, 0x4FCAB1, "机关敌方范围"),
    (0x625A20, 0x626520, "龙头的耐久、朝向、发射和火焰状态"),
    (0x629930, 0x62A938, "碉堡插值、附件、命中、目标表和投掷"),
    (0xBC7400, 0xBC742B, "等级插值"),
    (0x4FA3A0, 0x4FA899, "静态和移动对象登记与通知"),
    (0x944F0D, 0x945100, "移动对象接收"),
]


def zealot_tables(raw, offset):
    """从 RTTI 定位派生类名，验证各自的行动切换与目的地接口。"""
    def word(address):
        """按原 PE 节读取小端虚拟地址。"""
        return struct.unpack_from("<I", raw, offset(address))[0]

    tables = {}
    for table in range(0xE20C0C, 0xE24B9C + 1, 0x710):
        descriptor = word(word(table - 4) + 12)
        name = raw[offset(descriptor + 8):offset(descriptor + 88)].split(b"\0", 1)[0].decode("ascii")
        assert word(table + 0x634) == 0x50ED70
        assert word(table + 0x638) == 0x500DD0
        assert word(table + 0x618) == 0x832DF0
        assert word(table + 0x648) == 0x501050
        tables[hex(table)] = name
    return tables


def vehicle_tables(raw, offset):
    """校验 CNVehicle 和四个派生虚表的攻击检查入口。"""
    def word(address):
        """按 PE 节表定位虚拟地址。"""
        return struct.unpack_from("<I", raw, offset(address))[0]

    tables = {}
    for address in (0xE2529C, 0xE25994, 0xE2608C, 0xE26784, 0xE26E7C):
        start = offset(word(word(address - 4) + 12) + 8)
        tables[hex(address)] = raw[start:start + 80].split(b"\0", 1)[0].decode("ascii")
        assert word(address + 0x634) == 0x50ED70
        assert word(address + 0x638) == 0x500DD0
        assert word(address + 0x62C) == 0x505800
    for table, remove, apply in [(0xE25994, 0x831B30, 0x831B70),
                                 (0xE2608C, 0x831C30, 0x831C80),
                                 (0xE26784, 0x831B30, 0x8312F0)]:
        assert (word(table + 0x6E0), word(table + 0x6E4)) == (remove, apply)
    return tables


def collect():
    """核对相同的本地 EXE 和 PVF，不以别的版本地址填补缺项。"""
    base = json.loads(BASE.read_bytes())
    raw, _, _, offset = load_pe(ROOT / "raw-exe/DNF.exe")
    assert digest(raw) == base["exe_sha256"]
    assert digest((ROOT / "dnf-client/Script.pvf").read_bytes()) == base["pvf_sha256"]
    table = json.loads((BASE.parent/"passive-lifecycle-exe.json").read_bytes())["allocated_constructors"]
    ids = {20014, 20015, 30014, 30015, 30034, 30035, 30036, 30037, 30041, 30042, 30046, 48029, 30073, 30074, 240, 818, 1015, 8496, 1026, *range(1036,1048), *range(2000,2700,100)}
    ids.update((1024, 1031))
    return dict(exe_sha256=base["exe_sha256"], pvf_sha256=base["pvf_sha256"],
                pvf_version=base["pvf_version"],
                zealot_tables=zealot_tables(raw, offset), vehicle_tables=vehicle_tables(raw, offset),
                allocated_constructors={k:v for k,v in table.items() if ids.intersection(v)},
                ranges=[dict(start=hex(a),end_exclusive=hex(b),consumer=name,
                             sha256=digest(raw[offset(a):offset(b)])) for a,b,name in RANGES])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    result = collect()
    if parser.parse_args().check:
        assert result == json.loads(OUTPUT.read_bytes())
    else:
        OUTPUT.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf8")

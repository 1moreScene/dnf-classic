"""核验 Citris-60 的原生怪物发言缺口，并输出全部当前 Rust 怪物发言请求供复查。

MISSING 是按本版调用分支逐条审阅的清单。静态复核不能证明游戏中一定进入这些分支，
更新 Rust 实现后须按 source-calls.tsv 重审相关条目。工具不修改游戏、素材或工厂表。
"""
from collections import Counter, defaultdict
import csv
import hashlib
import json
from pathlib import Path
import re
import struct

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from audit_death_actions import original_monster_archive, relative, registry
from audit_monster_behavior import declarations, production
from exe_disasm import load_pe
from reference_ani import parse

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "artifacts/monster-audio/speech"
EVIDENCE = ROOT / "docs/pvf-script/evidence"
BATTLE = ROOT / "crates/game/src/dungeon/battle"

# 逐项静态核查的缺口，行格式为虚表回调、发言调用点、组内零基下标、事件、同分支已核实的声音。
# 带声音的条目只认同一调用分支，不能把一次发言当作该组所有文本的配音。
MISSING = """
7DAFF0 7DB064 0 攻击原槽4
7DB230 7DB2AB 0 攻击原槽7
7DC410 7DC49F 3 攻击原槽1
7DC410 7DC4D2 01 状态0随机二选一
7DC520 7DC599 2 攻击原槽0
7DC520 7DC5ED 01 状态0随机二选一
7DC640 7DC6DD 3 攻击原槽1
7DC640 7DC706 01 状态0随机二选一
7DDAF0 7DDD69 2 创建50069分支
7DDAF0 7DDEF9 2 创建50069另一分支
7DE3F0 7DE4C3 4 霸体分支
7DE3F0 7DE6EB 5 创建48043后
7E01B0 7E02B1 01 攻击原槽0随机二选一
7E1290 7E12F5 01 攻击原槽0随机二选一
7E1300 7E12F5 01 经7E1304跳转，攻击原槽0随机二选一
7E1650 7E1690 0 +274回调首次抽取小于10再二选一
7E1650 7E169E 1 +274回调首次抽取小于10再二选一
7E26A0 7E2849 0 状态17进入防御 DINGO_GUARD
7E26A0 7E297D 1 防御50%后二选一，由7E289A跳入
7E26A0 7E28E5 4 攻击原槽2 DINGO_ATK_SHIELD
7E26A0 7E296F 2 攻击原槽0投点小于50后二选一 DINGO_ATK,DINGO_SWORD
7E26A0 7E297D 3 攻击原槽0投点小于50后二选一 DINGO_ATK,DINGO_SWORD
7E29B0 7E2A30 2 攻击原槽0 R_HUMFRI_ATK,HUMFRI_IRONHAMMER
7E5EB0 7E5ED5 0 AI模式回调先过2%门槛
7E5F50 7E5F7F 01 +3008为1时换状态
7E68E0 7E6909 2 +274回调中472480判断通过
7E7650 7E766C 1 起身后状态5且通过5041E7死亡判定
7E9F10 7EA1E4 0 状态8的+2CC调用后
7E9110 7E96AF 5 +194回调的7E96AF分支
7E9110 7E96EF 6 +194回调的7E96EF分支
7E99E0 7E9B1F 7 攻击原槽6 R_B_HEADLESS
7E99E0 7E9B6B 4 攻击原槽2或5 B_HEADLESS_LANCE
7E99E0 7E9C07 0123 攻击原槽0、1、3、4随机四选一
7C9820 7C9990 0 +305C为零且计数小于3000
802A80 802C53 0 攻击原槽2 FLYDRAGON_MAD
804150 804156 0 +34C回调
804890 8048D6 0 +194回调中+3008为1，消费标志
804B50 804B95 0 +194回调中+3008为1，消费标志
804BE0 804C00 0 +194回调中+3008为1，消费标志
865490 86552F 6 状态23在862C20之后
80BB40 80BB61 1 状态35且+310C小于3
80BB40 80BBD9 2 攻击原槽2 LIGHT_GUARD_SHINE
80CD00 80CD41 1 状态24提升计数 CONDITION_HASTE
80CD00 80CDF0 2 状态34 FIRE_GUARD_LAUGH
80CEC0 80D0FB 0 +6F8地图守卫起身结束且+3097置位
80DAC0 80DB14 2 攻击原槽3计数0 HAMMER_KING_01
80DAC0 80DB14 3 攻击原槽3计数1 HAMMER_KING_02
80DAC0 80DB14 4 攻击原槽3计数2 HAMMER_KING_03
810780 810823 12 状态27或28且+3080等于负一
812B20 812DAF 0 召唤时钟首次到期 R_HAMMER_KING
824610 824757 1 +274回调的+2D0调用后
8287F0 8288D9 2 原槽3首次过帧7且在827D10前
8287F0 828908 0 原槽2首次过帧7且在827F00前
837E50 837E75 0 +60C回调先过2%门槛
838000 838086 1 +410回调生命请求首次不高于四分之一
8394C0 839607 2 状态5在50EF20前且通过5041E7死亡判定
83A1D0 83A321 2 +6E4同伴列切入零 SHIELD_ICE,WINDSHIELD_LOOP
83A530 83A589 01 退出状态17且+3014为2
83A530 83A5A2 3 退出状态17且+3014为1
83C7D0 83C834 3 退出状态17且+3014为1
83C7D0 83C905 2 装入附加后播放光环音之前 AURA_FURY
83CB50 83CC02 01 +194回调检查+3014为2
83F770 83F7BB 0 +164回调检查对象类别和派生类
83F7D0 83F81E 1 +168回调检查对象类别和派生类
841930 841ADC 01 状态18随机二选一 TAU_ROAR
841930 841B78 2 防御分支
843800 843A2B 0 启动抓取保护
844150 8447EF 1 解除抓取保护
848B20 848CA3 4 +274回调在B48BA0调用后
84BAD0 84BBFC 234 +5EC命令接收分支三选一 GOBLIN_COMMAND
84C570 84C2A4 8 84C280公共入口的+46C检查通过（+238和+60C调用）
84C570 84C5AA 7 状态8且+304C等于1
84C570 84C615 56 状态5的50%求援后随机二选一且通过5041E7死亡判定
84D730 84D916 23 +6E4回调挂附加后二选一 AURA_FURY
8522C0 8523EC 234 +5EC命令接收分支三选一 GOBLIN_COMMAND
86D260 86D361 2 状态5在86D1A0后且通过5041E7死亡判定
870F30 871021 0 攻击原槽1
870F30 87103D 2 攻击原槽2
870F30 8710A8 3 攻击原槽3
8718F0 871A29 2 攻击原槽4
8718F0 871A55 1 攻击原槽3
8718F0 871AA6 0 攻击原槽2
871AD0 871BAE 2 攻击原槽4
871AD0 871BC3 3 攻击原槽5
878750 878012 0 经878774调用877DE0的攻击原槽0 R_PIPE_ATK
878870 8788E1 0 攻击原槽0
87D010 87D101 3 攻击原槽3且+303C为零 R_THIEF_THROW
87D010 87D147 5 攻击原槽5且+303C为零 MYOJIN_WHISTLE
87D250 87D39C 6 首次HP严格小于最大HP右移一位 MYOJIN_ORDER
"""

# 这些词条在公共入口可以 15% 抽取，此处核对另一个直接请求场合的入口。
EXTRA = {
    0x7D82F0: (0x7D830E, 0, "[on attack]", "攻击者回调读取原槽不等于4", ""),
    0x7D8EE0: (0x7D8F09, 25, "[on appear]", "首次状态非零且+307C未置位", ""),
    0x871750: (0x8717FD, 25, "[on appear]", "对象登记回调收到自身", ""),
    0x871820: (0x8718CD, 25, "[on appear]", "对象登记回调收到自身", ""),
    0x871EE0: (0x871F14, 25, "[on appear]", "对象登记回调收到自身", ""),
    0x8718F0: (0x86EFB5, 22, "[on die]", "经871ABA调用86EF70进入死亡", "HM_DIE"),
    0x871AD0: (0x86EFB5, 22, "[on die]", "经871C1B调用86EF70进入死亡", "HM_DIE"),
    0x870F30: (0x86EFB5, 22, "[on die]", "经870FEA调用86EF70进入死亡", "HM_DIE"),
}
HEADER = "ID 事件 地址 台词组 声音标签 判断 名称 RTTI 回调 下标 词条 正文"


def write_table(file, fields, rows):
    """按制表符分隔保留所有编号和词条，不把引用复用算作独立录音。"""
    with (OUT / file).open("w", encoding="utf-8", newline="") as stream:
        writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
        writer.writerow(fields.split())
        writer.writerows(rows)


def source_calls():
    """只取非测试模块的请求表达式，保留 Rust 路径和行号便于复核派生类范围。"""
    pattern = re.compile(r"\b(?:request_speech(?:_with_chance)?|request_etc_(?:pair|choice)|Request::(?:Action|Frame|Situation|Choice))\s*[({]")
    callers = []
    for path in sorted([BATTLE.with_suffix(".rs"), *BATTLE.rglob("*.rs")]):
        if "tests" in path.parts or path.stem.endswith(("test", "tests")):
            continue
        code = production(path)
        for hit in pattern.finditer(code):
            line = code.count("\n", 0, hit.start()) + 1
            prefix = code[code.rfind("\n", 0, hit.start()) + 1:hit.start()]
            if "//" in prefix or re.search(r"\bfn\s+$", prefix):
                continue
            end = hit.end()
            depth = 1
            while depth and end < len(code):
                depth += int(code[end] in "({") - int(code[end] in ")}")
                end += 1
            if code[end:].lstrip().startswith("=>"):
                continue
            callers.append((path.relative_to(ROOT).as_posix(), line, " ".join(code[hit.start():end].split())))
    write_table("source-calls.tsv", "文件 行号 请求", callers)
    return callers


def native_calls(raw, offset):
    """记录候选的显式 +568、+56C 与直接 501530 调用，不把所有同偏移指令都认作怪物。"""
    dis = Cs(CS_ARCH_X86, CS_MODE_32)
    start, stop = 0x7B0000, 0x87E000
    code = raw[offset(start):offset(stop)]
    result = {}
    for match in re.finditer(rb"\xff[\x90-\x97][\x68\x6c]\x05\0\0", code):
        va = start + match.start()
        instructions = list(dis.disasm_lite(match[0], va))
        if len(instructions) == 1 and instructions[0][2] == "call":
            result[va] = instructions[0][3]
    for match in re.finditer(rb"\xe8", code):
        va = start + match.start()
        target = va + 5 + struct.unpack_from("<i", raw, offset(va) + 1)[0]
        if target == 0x501530:
            result[va] = "501530"
    return result


def callbacks(raw, offset, archive, listing):
    """用同版工厂的最终虚表绑定回调，验证 656 个模板的文本与场合入口。"""
    factory = json.loads((EVIDENCE / "monster-native-types.json").read_bytes())
    if (factory["exe_sha256"] != hashlib.sha256(raw).hexdigest()
            or factory["pvf_sha256"] != hashlib.sha256(archive.data).hexdigest()):
        raise ValueError("工厂证据与 EXE 或原版 PVF 不匹配")
    if set(map(int, factory["monsters"])) != set(listing):
        raise ValueError("工厂证据与 monster.lst 不匹配")
    wanted = {int(line.split()[0], 16) for line in MISSING.strip().splitlines()} | EXTRA.keys()
    owners = defaultdict(list)
    for key, m in factory["monsters"].items():
        table = int(m["vtable"], 16)
        methods = struct.unpack_from(f"<{0x6FC // 4}I", raw, offset(table))
        if methods[0x568 // 4] != 0x501510 or methods[0x56C // 4] != 0x5041D0:
            raise ValueError(f"{key} 发言虚表改变")
        for slot, address in enumerate(methods):
            # 80CEC0 是共有的唤醒回调。这里只复核第一版清单的 50064，扩展覆盖单独报告。
            if address == 0x80CEC0 and key != "50064":
                continue
            if address in wanted:
                owners[address].append((int(key), m["type"][4:-2], slot * 4))
    if set(owners) != wanted:
        raise ValueError("存在没有注册虚表的发言回调")
    return owners


def situation_lines(archive, listing):
    """以 MOB 原始顺序保留组内下标，同时逐帧排除四个样本中攻击 ANI 自带音效。"""
    groups = Counter()
    lines = defaultdict(list)
    names = {}
    for i, path in listing.items():
        doc = declarations(archive.read(path))
        names[i] = doc["[name]"][0][0]
        for group in doc["[speech on situation]"]:
            groups.update(group[::3])
            lines[i].extend(s for k, s in zip(group[::3], group[1::3]) if k == "[on etc]")
        if i in (53, 711, 1072, 55012):
            for action in doc["[attack motion]"][0]:
                ani = parse(archive.read(relative(path, action)))
                if any(p["code"] == 16 for f in ani["frames"] for p in f["parameters"]):
                    raise ValueError(f"{i} 攻击原槽出现 ANI 声音，需重查")
    print("MOB 场合行数", dict(groups))
    return names, lines


def extra_calls(archive, listing, calls, owners, names, text):
    """核实已由一般场合声明覆盖，但缺少实例回调直接发言的分支。"""
    result = []
    for callback, (site, group, label, event, sound) in EXTRA.items():
        if "0x56c" not in calls[site]:
            raise ValueError(f"未找到直接请求 {site:X}")
        for i, kind, slot in owners[callback]:
            doc = declarations(archive.read(listing[i]))
            candidates = [key for row in doc["[speech on situation]"]
                          for tag, key, n in zip(row[::3], row[1::3], row[2::3])
                          if tag == label and (label != "[on attack]" or int(n) == group)]
            if len(candidates) != 1:
                raise ValueError(f"{i} 台词需重新核查 {group}")
            key, = candidates
            result.append([i, event, f"{site:X}", f"{group} {label}", sound, "复核派生类直接请求",
                           text[names[i][4:-1]], kind, f"+{slot:X} {callback:X}", -1, key, text[key[4:-1]]])
    write_table("extra.tsv", HEADER, sorted(result))
    return result


def report():
    """把已审阅分支与实际登记的回调、MOB 词条与原始声音键相交。"""
    OUT.mkdir(parents=True, exist_ok=True)
    raw, _, _, offset = load_pe(ROOT / "raw-exe/DNF.exe")
    archive = original_monster_archive()
    listing = registry(archive, "monster")
    text = dict(line.split(">", 1) for line in (ROOT / "dnf-client/Strings/monster.txt")
                .read_text("gbk").splitlines() if ">" in line)
    owners = callbacks(raw, offset, archive, listing)
    calls = native_calls(raw, offset)
    names, lines = situation_lines(archive, listing)
    callers = source_calls()
    out, reviewed = [], set()
    for row in MISSING.strip().splitlines():
        callback, site, indices, event, *sounds = row.split()
        address = int(site, 16)
        code = calls[address]
        if not ("0x56c" in code or "0x568" in code or code == "501530"):
            raise ValueError(f"发言调用点不匹配 {site}")
        for name in sounds:
            for tag in name.split(","):
                if tag.encode("utf-16le") + b"\0\0" not in raw:
                    raise ValueError(f"缺声音字符串 {tag}")
        if code == "501530":
            event += "，再经501530抽取15%"
        for i, kind, slot in owners[int(callback, 16)]:
            for num in map(int, indices):
                if num >= len(lines[i]):
                    continue
                key = lines[i][num]
                if not (key.startswith("<7::") and key[4:-1] in text):
                    raise ValueError(f"词条不存在 {i} {key}")
                reviewed.add(address)
                out.append([i, event, site, "24 [on etc]", ",".join(sounds), "复核原生气泡请求",
                            text.get(names[i][4:-1], ""), kind, f"+{slot:X} {callback}", num,
                            key, text[key[4:-1]]])
    if len({(r[0], r[2], r[-3]) for r in out}) != len(out):
        raise ValueError("重复发言记录")
    write_table("missing.tsv", HEADER, sorted(out))
    extra = extra_calls(archive, listing, calls, owners, names, text)
    other = {int(r[2], 16) for r in extra}
    write_table("native-sites.tsv", "地址 指令操作数 已列复核",
                ((f"{va:X}", code, "24" if va in reviewed else "其他场合" if va in other else "未列")
                 for va, code in sorted(calls.items())))
    print("编号", len({r[0] for r in out}), "调用点", len(reviewed), "请求", len(out),
          "编号和下标", len({(r[0], r[-3]) for r in out}), "词条", len({r[-2] for r in out}),
          "候选指令", len(calls), "当前项目请求位置", len(callers))
    print("其他场合", len(extra), "其他场合编号", len({r[0] for r in extra}),
          "合计去重编号", len({r[0] for r in out + extra}))


if __name__ == "__main__":
    report()

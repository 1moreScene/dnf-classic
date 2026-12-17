"""固定版本可破坏物的可复核地址、指令区间指纹和服务端来源。"""
import argparse
import hashlib
import json

from exe_disasm import load_pe
from version_manifest import ROOT, load_sources

OUTPUT = ROOT / "docs/pvf-script/evidence/breakable-exe.json"
RANGES = [
    (0x42a34b, 0x42a942, "START_MAP"),
    (0x493b60, 0x494215, "特殊物件构造、隐藏怪、陷阱、道具绑定"),
    (0x494893, 0x494a17, "房间随机数初始化"),
    (0x495d00, 0x495d30, "调用特殊物件工厂"),
    (0x4decc0, 0x4dee00, "角色安装攻击资料"),
    (0x61bd90, 0x61c320, "CNCutableGrass 移动、判交、命中、反馈"),
    (0x61c380, 0x61c500, "草配置和上限"),
    (0x61c710, 0x61c790, "草移除"),
    (0x5ee150, 0x5ee157, "次数递增"),
    (0x61f540, 0x61f83a, "CNMapObject 绑定方法与整数槽"),
    (0x61ef80, 0x61f050, "普通受击入口"),
    (0x4ac520, 0x4ac650, "受击扣血与状态发送"),
    (0x4aaa00, 0x4aab00, "写入耐久与数字"),
    (0x61eaa0, 0x61ebdf, "释放阶段、恢复和移除"),
    (0x61ee50, 0x61ef80, "最终反馈"),
    (0x6207b0, 0x6207ce, "按道具、陷阱、隐藏怪顺序分派"),
    (0x620570, 0x620790, "地面物品"),
    (0x61e800, 0x61e940, "控制端直接创建或发送预警"),
    (0x61ec90, 0x61ed00, "隐藏怪"),
    (0x61fc86, 0x61fd90, "延迟创建"),
    (0x5ee9d0, 0x5eeaa0, "宝箱残留动画"),
    (0x5f1a20, 0x5f1a57, "CNVilMarkBoxMapObject 追加声音"),
    (0x625750, 0x625812, "CNCystalPillar 正伤害和受击转发"),
    (0x61fca3, 0x61fced, "受击动画结束后恢复基本动作"),
    (0x942c54, 0x942cf0, "SET_STATE"),
    (0x944433, 0x944500, "HIT"),
    (0x9459a1, 0x945a00, "DESTROY_OBJECT"),
]


def digest(data):
    """对实际文件或指令字节计算指纹。"""
    return hashlib.sha256(data).hexdigest()


def collect():
    """服务端完整源码可由 CITRIS_SERVER 指定，精简参考目录缺文件时查找客户端同级发行包。"""
    sources = load_sources()
    client = sources["client"]
    server = sources["server"]
    rules = "Rules/Dungeon/DropAndLootRules.cs"
    base = "src/Citris60.Server"
    if not (server / base / rules).exists():
        server = client.parents[1] / "Citris60-Server"
    raw, _, _, offset = load_pe(ROOT / "raw-exe/DNF.exe")
    assert digest(raw) == "93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a"
    pvf = digest((ROOT / "dnf-client/Script.pvf").read_bytes())
    assert pvf == "5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230"
    constructors = json.loads((OUTPUT.parent / "passive-lifecycle-exe.json").read_bytes())["allocated_constructors"]
    return dict(exe_sha256=digest(raw), pvf_sha256=pvf, pvf_version=50325,
                allocated_constructors={k: constructors[k] for k in (
                    "0x49c150","0x5ee0c0","0x60f0f0","0x5ee9a0","0x5eeb00","0x60db90","0x5f19f0","0x60c320","0x60a7d0","0x5ee3f0")},
                ranges=[dict(start=hex(a), end_exclusive=hex(b), consumer=what,
                             sha256=digest(raw[offset(a):offset(b)])) for a,b,what in RANGES],
                server_sha256={path: digest((server / base / path).read_bytes()) for path in (
                    rules, "Handlers/Dungeon/DungeonRoomsHandler.cs", "Handlers/Dungeon/CombatHandler.cs",
                    "Rules/Dungeon/DungeonAndTowerPackets.cs", "Models/CoreModels.cs", "Session/Dungeon/DungeonWorldState.cs", "Net/PeerRelayServer.cs")})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    result = collect()
    if parser.parse_args().check:
        assert result == json.loads(OUTPUT.read_bytes())
    else:
        OUTPUT.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf8")

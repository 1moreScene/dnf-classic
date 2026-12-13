"""复核快捷栏原始代码、键盘默认值、两张消息分发表及本地参考服。"""
import argparse
import hashlib
import json
import struct
from pathlib import Path

from exe_disasm import ROOT, load_pe
from version_manifest import load_sources

REPORT = ROOT / 'docs/resources/evidence/skill-quickslot-rea.json'
RANGES = [
    (0x44F4EB, 0x44F593, '按键设置 20..31'),
    (0x449D50, 0x449E6A, '设置读入两排绑定'),
    (0x56A810, 0x56A940, '按下沿与两排优先级'),
    (0x428A3C, 0x428D79, 'SKILL_INFO 原单树、分配和扩展槽开关'),
    (0x4159D9, 0x415ADF, 'CHANGE_SKILLSLOT 成功与失败'),
    (0x56AB50, 0x56AC90, '按下标查找并交换引用'),
    (0x56AF40, 0x56B073, '换位检查与提交'),
    (0xA4BD90, 0xA4C060, '两排槽位几何'),
    (0xA4DAC0, 0xA4DB60, '鼠标按下与捕获'),
    (0x94F3A0, 0x94F5C0, '技能拖动对象'),
    (0xA6C1A3, 0xA6C1DF, '指针图标'),
    (0xA45FFC, 0xA46080, '释放命中、技能比对、提交与音效'),
    (0xA53E8F, 0xA5406C, '快捷栏绘制调用'),
    (0xA42F90, 0xA43020, '键帽绘制'),
    (0x561AB0, 0x561DD6, '技能图标、等级、冷却调用'),
    (0x560DC2, 0x561045, '等级数字'),
    (0x560C40, 0x560CE0, '取剩余时间'),
    (0x483A20, 0x483AED, '裁剪高度和冷却结束动画'),
    (0x484C63, 0x484C97, '读取冷却资源'),
]
FILES = ['Rules/World/WorldAndPvpPackets.cs', 'Rules/World/CharacterGrowthAndSkills.cs',
         'Proto/Core/CitrisCompat.cs', 'Handlers/Items/SkillHandlers.cs',
         'Data/Character/CharacterStore.Skills.cs']


def check(server):
    """按原地址重新读取 PE。完整参考服未配置时显式列出无法对照的文件。"""
    report = json.loads(REPORT.read_bytes())
    data, _, _, offset = load_pe(ROOT/'raw-exe/DNF.exe')
    assert hashlib.sha256(data).hexdigest() == report['exe_sha256']

    def u32(va):
        """读取 PE 虚拟地址中的小端无符号整数。"""
        return struct.unpack_from('<I', data, offset(va))[0]

    assert u32(0x41FFF0 + 4*data[offset(0x4202B8 + 29)]) == 0x4159D9
    assert u32(0x438438 + 4*19) == 0x428A3C
    for i, key in enumerate(report['original_keys']):
        va = 0x44F4EB + 14*i
        assert data[offset(va):offset(va+10)] == bytes([0x6A, key, 0x6A, 20+i]) + bytes.fromhex('b978ca0801e8')
        assert va + 14 + u32(va+10) == 0xB47D50
    for start, end, name in RANGES:
        section = data[offset(start):offset(end)]
        assert hashlib.sha256(section).hexdigest() == report['ranges'][name]['sha256'], name
    server_root = (server or load_sources()['server'])/'src/Citris60.Server'
    for path in FILES:
        file = server_root/path
        if not server and not file.exists():
            print('仓内节选不含', path, '可指定 --server 复核')
            continue
        assert hashlib.sha256(file.read_bytes()).hexdigest() == report['server_sha256'][path], path
    print('已核对', len(RANGES), '个代码区间、两个分发表和十二组键位')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--server', type=Path, help='完整 Citris60-Server 根目录')
    check(parser.parse_args().server)

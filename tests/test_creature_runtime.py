"""核对 Citris-60 的宠物工厂、动作、技能阈值、联机物件和实际战斗用例。"""
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess


ROOT = Path(__file__).resolve().parents[1]


def verify_native():
    """逐个核对控制席、动作分派、移动、数值和两侧物件创建的原始调用。"""
    raw = (ROOT / "raw-exe/DNF.exe").read_bytes()
    assert hashlib.sha256(raw).hexdigest() == "93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a"
    for address, target in (
        (0x890FC6, 0x8908B0), (0x89106D, 0x890C60), (0x890F40, 0x51F090),
        (0x88DF4A, 0x88DD10), (0x88C07A, 0x88BE20), (0x88D8C5, 0x88D760),
        (0x88A42B, 0x5348A0), (0x88DACB, 0x5348A0), (0x88E1DB, 0x5348A0),
        (0x88EA70, 0x5348A0), (0x88E1E3, 0x4F97C0), (0x88EA78, 0x4F97C0),
        (0x6D680B, 0x4FAF50), (0x6D6E6B, 0x4FAF50), (0x6D7500, 0x4FAF50),
        (0x6D89EC, 0x4FAF50), (0x6D8585, 0x4FA3A0), (0x886350, 0x4FA3A0),
        (0x886385, 0x4FA3A0), (0x886477, 0x4FA3A0), (0x886683, 0x4FA3A0),
        (0x886707, 0x4FA3A0), (0x88A1A3, 0x4FA3A0), (0x88B557, 0x4FA3A0),
        (0x88D5EA, 0x4FA3A0), (0x88EC19, 0x4FA3A0), (0x893CED, 0x4FA3A0),
        (0x532FA2, 0x5378F0), (0x533388, 0x532C30), (0x5341CF, 0x537A50),
        (0x534FE2, 0x533120), (0x535728, 0x534180), (0x88A49C, 0x5356D0),
        (0x888BA3, 0x5356D0), (0x889266, 0x537490), (0x88906F, 0x4FA3A0),
        (0x8890A8, 0x4FA3A0), (0x8892A2, 0x8890C0), (0x894632, 0x894450),
        (0x886F62, 0x537490), (0x8874E8, 0x534F30), (0x887642, 0x8876B0),
        (0x88CA93, 0x88C360), (0x88CABD, 0x88C570),
        (0x888549, 0x5356D0), (0x8851F9, 0x5356D0), (0x892E58, 0x537490),
    ):
        assert raw.startswith(b"\xe8" + struct.pack("<i", target - address - 5), address - 0x400000), hex(address)
    assert struct.unpack_from("<I", raw, 0xE80F14 - 0x400000)[0] == 0x886C30
    assert struct.unpack_from("<I", raw, 0xD15FF4 - 0x400000)[0] == 0x3C23D70A
    for table in (0xE83DE4, 0xE845E4):
        assert struct.unpack_from("<II", raw, table + 0xB8 - 0x400000) == (0x4F81E0, 0x4A61A0)
    for address in (0x889175, 0x894505, 0x8891EE, 0x89457E):
        assert raw.startswith(b"\xff\x90\xbc\x00\x00\x00", address - 0x400000)
    for table, update, change in (
        (0xE831E4, 0x88A240, 0x88A090), (0xE835E4, 0x88D610, 0x88D8A0),
        (0xE839E4, 0x893DE0, 0x893B30), (0xE841E4, 0x88B920, 0x88C060),
        (0xE849E4, 0x8906A0, 0x890FB0), (0xE853DC, 0x885780, 0x885860),
        (0xE859D4, 0x886250, 0x886090), (0xE85DD4, 0x886730, 0x886550),
        (0xE86DD4, 0x88B570, 0x88B420), (0xE87FCC, 0x88EEA0, 0x88EC40),
        (0xE825E4, 0x88A490, 0x88A860), (0xE829E4, 0x88DB20, 0x88DF10),
        (0xE82DE4, 0x88E280, 0x88E4E0), (0xE83DE4, 0x888BA0, 0x8891A0),
        (0xE845E4, 0x893F90, 0x894530), (0xE84DE4, 0x88AF90, 0x88ADB0),
        (0xE861D4, 0x888540, 0x888A30), (0xE865D4, 0x88D030, 0x88D450),
        (0xE869D4, 0x8851F0, 0x8854F0), (0xE8904C, 0x892FA0, 0x892E40),
    ):
        for offset, target in ((0x194, update), (0x238, change)):
            assert struct.unpack_from("<I", raw, table + offset - 0x400000)[0] == target, hex(table)

    # 控制物件的状态推进与主动攻击入口均从相同 PE 映射读取。
    for table, update in (
        (0xD9B654, 0x6D53B0), (0xD9B9EC, 0x6D5870), (0xD9BD84, 0x6D5A80),
        (0xD9C84C, 0x6D5BE0), (0xD9CBE4, 0x6D6130), (0xD9D314, 0x6D6680),
        (0xD9D6AC, 0x6D6CE0), (0xD9DA44, 0x6D7780), (0xD9DDDC, 0x6D7390),
        (0xD9E174, 0x6D8170), (0xD9E50C, 0x6D7F50), (0xD9E8A4, 0x6D84C0),
        (0xD9EC3C, 0x6D8770),
    ):
        assert struct.unpack_from("<I", raw, table + 0x194 - 0x400000)[0] == update, hex(table)
    for offset, target in ((0x44, 0x408880), (0x48, 0x408890), (0x2CC, 0x4FA8F0)):
        assert struct.unpack_from("<I", raw, 0xD9DA44 + offset - 0x400000)[0] == target


def verify_resources():
    """检查从 Citris-60 挑选的主体、附层、技能图像及音效与相应包哈希。"""
    root = ROOT / "dnf-client"
    for stem in ("creature", "creature-skill", "creature-attack"):
        for group in ("resources", "audio"):
            manifest = json.loads((root / f"{stem}-{group}.json").read_bytes())
            assert manifest["packages"]
            for package in manifest["packages"]:
                path = root / (package["output"] if group == "resources" else package["path"])
                assert hashlib.sha256(path.read_bytes()).hexdigest() == package["sha256"], path


def verify_attack_frames(directory):
    """逐个核实宽屏取样的开始、退态和途中帧，立即发射及退态发射可能只有两个阶段。"""
    directory = Path(directory)
    cases = {
        0: (4, 5, 8, 10, 12, 13, 14, 22),
        1: (2, 3, 4, 5, 6, 8, 9, 10, 11, 13, 14, 18, 22, 23, 24),
    }
    images = set()
    for tier, species in cases.items():
        for creature in species:
            for phase in ("start", "active", "end"):
                path = directory / f"cre-{creature}-{tier}-{phase}.png"
                if phase == "active" and not path.exists():
                    continue
                data = path.read_bytes()
                assert data[:8] == b"\x89PNG\r\n\x1a\n", path
                assert struct.unpack_from(">II", data, 16) == (854, 480), path
                assert data.endswith(b"IEND\xaeB\x60\x82"), path
                images.add(hashlib.sha256(data).digest())
    assert len(images) >= len(set(cases[0]) | set(cases[1]))
    return len(images)


def main():
    """在原始归档上执行 CRE 遍历、两段时间、变身、命中、物件收发和宽屏离屏渲染。"""
    verify_native()
    verify_resources()
    subprocess.run([
        "cargo", "test", "--offline", "--config", "profile.test.package.dnf-game.opt-level=0",
        "--config", "profile.test.package.dnf-client.opt-level=0",
        "--config", "profile.test.package.dnf-protocol.opt-level=0",
        "--config", "profile.test.package.dnf-pvf.opt-level=0",
        "-p", "dnf-pvf", "-p", "dnf-game", "-p", "dnf-client",
        "--lib", "creature", "--", "--nocapture", "--test-threads=2",
    ], cwd=ROOT, check=True)
    if directory := os.getenv("DNF_CREATURE_ATTACK_SCREEN_DIR"):
        verify_attack_frames(directory)


if __name__ == "__main__":
    main()

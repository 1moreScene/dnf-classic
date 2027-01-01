"""验证宠物物品栏、个人信息和宠物道具窗口。"""
import hashlib
from pathlib import Path
import struct
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def verify_client():
    """固定 60 客户端及 .text 中两个窗口复用的预览、状态条、孵化与改名调用。"""
    raw = (ROOT / "raw-exe/DNF.exe").read_bytes()
    assert hashlib.sha256(raw).hexdigest() == "93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a"
    code = 0x400000
    for va, target in (
        (0x971BA9, 0xA0AE80), (0xA0C32D, 0xA0AE80),
        (0xA0AEFD, 0xA0A7A0), (0xA0AFE8, 0xA09600),
        (0xA0AFEE, 0xA096F0), (0xA0AFF4, 0xA097D0),
        (0x9A9D45, 0x489910), (0x9C834C, 0x534E80),
        (0xA22C52, 0xA22B60), (0xA22C5D, 0xA22960),
        (0xA22BC8, 0xC5BBED), (0x44C98C, 0x403BF0),
        (0x44DDE4, 0x8B5000), (0x44E166, 0xB3C400),
        (0xB3BC75, 0xB3B680), (0xB3BCA1, 0xB3B740), (0xB3B7E6, 0xC5BBED),
        (0xA098D4, 0xC5BBED), (0x534DA7, 0xC5BBED),
        (0xA54754, 0xA46C50), (0x533939, 0x43F720),
    ):
        assert raw[va-code:va-code+5] == b"\xe8" + struct.pack("<i", target - va - 5), hex(va)
    for va, payload in (
        (0x9A9E04, "68 a0 08 00 00"), (0x48995B, "6a 69"),
        (0xA22976, "6a 67"), (0xA228B8, "6a 31 68 60 dd d2 00"),
        (0x44C919, "68 d4 d3 d1 00"), (0xA22B69, "68 48 a6 d0 00"),
        (0xA22B80, "68 a2 08 00 00"), (0xA22BA7, "8b 35 3c 3c 16 01"),
        (0xA22BF6, "ff 52 18"), (0xA22BFD, "68 a1 08 00 00"),
        (0x44DDDF, "68 40 f6 d1 00"), (0xD1C2A0, "40 bc b3 00"),
        (0xA098C2, "68 6f 02 00 00"), (0x534D8E, "68 6f 02 00 00"),
        (0x532243, "83 ef 14"), (0x53224A, "ff 92 b8 03 00 00"),
        (0xE8259C, "60 4d 53 00"), (0x534E3C, "68 e6 c8 9b ff"),
        (0xA22D57, "6a 10"), (0xA22DDA, "6a 09 6a 0b 6a 0a 6a 09"),
        (0xA22E27, "6a 0c 6a 0e 6a 0d 6a 0c"),
        (0x532233, "ff 92 b0 03 00 00"), (0xE82594, "e0 36 53 00"),
        (0x533715, "6a 23 68 60 dd d2 00"), (0x533755, "6a 24 68 60 dd d2 00"),
        (0x533791, "6a 39 68 60 dd d2 00"), (0x5337CE, "6a 3a 68 60 dd d2 00"),
    ):
        assert raw.startswith(bytes.fromhex(payload), va-code), hex(va)
    assert raw.startswith("[prohibited name]\0".encode("utf-16le"), 0xD1D3D4-code)
    assert raw.startswith("Etc/SlangList.etc\0".encode("utf-16le"), 0xD1F640-code)
    assert raw.startswith(b"\0\0", 0xD0A648-code)


def main():
    """通过客户端库加载原始脚本和图片，执行宠物物品栏的宽屏离屏测试。"""
    verify_client()
    subprocess.run([
        "cargo", "test", "--offline", "--config", "profile.test.package.dnf-game.opt-level=0",
        "--config", "profile.test.package.dnf-client.opt-level=0",
        "--config", "profile.test.package.dnf-protocol.opt-level=0",
        "--config", "profile.test.package.dnf-pvf.opt-level=0",
        "-p", "dnf-client", "--lib",
        "game_ui::creature_inventory::tests::", "--", "--nocapture"
    ], cwd=ROOT, check=True)


if __name__ == "__main__":
    main()

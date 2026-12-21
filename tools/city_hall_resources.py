"""从 Citris-60 读取 CNCityHallGateMonster 的退场动画、粒子和已登记声音。"""
import posixpath
import re

from audio_resources import build as build_audio
from dungeon_resources import collect_maps
from exe_disasm import load_pe
from town_area_resources import Archive, ROOT, load_sources, parse, sha
from ui_resources import EXE_HASH


def collect():
    """按固定 EXE 的调用参数追踪 PVF 依赖，仅创建增量包或比对已有输出。"""
    client = load_sources()["client"]
    root = ROOT / "dnf-client"
    raw, _, _, offset = load_pe(ROOT / "raw-exe/DNF.exe")
    if sha(raw) != EXE_HASH:
        raise ValueError("市政厅引用地址与当前 EXE 版本不符")
    pvf = Archive.open(client / "Script.pvf")
    images, scripts = set(), {}

    def literal(address):
        """按虚拟地址读取原调用点引用的 UTF-16 字符串。"""
        start = offset(address)
        end = next(i for i in range(start, len(raw), 2) if raw[i:i + 2] == b"\0\0")
        return raw[start:end].decode("utf-16le")

    def read(path):
        """记录参与收集的每份脚本正文摘要。"""
        data = pvf.read(path)
        scripts[path] = sha(data)
        return data

    def animation(path):
        """按实际 ANI 图像表收集图集，保留重复帧共用的同一份 IMG。"""
        for image in parse(read(path))["image_paths"]:
            if image["text"]:
                images.add("sprite/" + image["text"].lower().replace("\\", "/"))

    # 874B6E 和 874C29 直接传入残骸 ANI 与碎片 PTL。碎片动画相对 PTL 定位。
    animation(literal(0xE7E040).lower())
    particle = literal(0xE7DFE8).lower()
    for name in re.findall(r"`([^`]+\.ani)`", read(particle).decode("cp949"), re.I):
        animation(posixpath.normpath(posixpath.join(posixpath.dirname(particle), name.lower())))
    collect_maps(client, root, images, scripts, group="cityhall")
    # 87421E、87471A、874738。DOOR_CRASH 在本版 XML 中未登记，交给公共入口记录缺项。
    tags = {literal(address) for address in (0xE7DF9C, 0xE7DFC8, 0xE7DFB0)}
    build_audio(client, root, False, breakables=tags, breakable_group="cityhall")


if __name__ == "__main__":
    collect()

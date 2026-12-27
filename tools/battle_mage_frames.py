"""执行本机战斗法师客户端的宽屏回放并生成左右朝向索引，保留 Rust 原始 PNG。"""
import argparse
import os
import re
import struct
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
REPORT = ROOT / "artifacts/battle-mage"
WEAPONS = {33023: "矛", 33324: "棍棒", 33622: "魔杖", 33925: "法杖", 34236: "扫把（外观对照）"}
TITLES = {
    "65": "圆舞棍", "65-hit": "圆舞棍 · 决斗场抓取", "66": "流星闪影击", "68": "强袭流星打",
    "69": "煌龙偃月", "69-hit": "煌龙偃月 · 决斗场爆炸",
    "chaser-23002": "炫纹 · 无属性", "chaser-23003": "炫纹 · 火属性",
    "chaser-23004": "炫纹 · 冰属性", "chaser-23005": "炫纹 · 暗属性",
    "chaser-23006": "炫纹 · 光属性", "press": "炫纹强压",
    "teana-before": "变身前", "teana-cast": "施放", "teana-change": "变身",
    "teana-stay": "待机", "teana-attack1": "普攻一段", "teana-attack2": "普攻二段",
    "teana-attack3": "普攻三段", "teana-dashattack": "冲刺攻击", "teana-jumpattack": "跳跃攻击",
    "teana-upper": "上挑", "teana-swing": "横扫", "teana-lift": "升起",
    "teana-end": "结束", "teana-back": "还原", "teana-after": "还原后",
}
for item, name in WEAPONS.items():
    for label, pose in [("attack-0", "龙花霸一段"), ("attack-1", "龙花霸二段"),
                        ("attack-2", "龙花霸三段"), ("poke", "圆舞棍"), ("swing", "碎霸")]:
        TITLES[f"{item}-{label}"] = f"{item} {name} · {pose}"


def replay(binary):
    """用客户端自身运行真实画布比较；仅在测试成功后收集帧。"""
    REPORT.mkdir(parents=True, exist_ok=True)
    frames = Path(tempfile.mkdtemp(dir=REPORT, prefix="frames-"))
    command = [str(binary.resolve())] if binary else [
        "cargo", "test", "--locked", "--offline", "-j1", "-p", "dnf-client", "--lib", "--",
    ]
    subprocess.run(command + ["battle_mage", "--test-threads=1"], cwd=ROOT,
                   env=dict(os.environ, DNF_BATTLE_MAGE_FRAMES=str(frames)), check=True)
    return frames


def inspect(frames):
    """只读取 PNG 文件头和原始文件名，检查尺寸、覆盖阶段和左右时间对。"""
    result = {}
    for image in frames.glob("*.png"):
        match = re.fullmatch(r"([a-z0-9-]+)-(Left|Right)-(\d+)", image.stem)
        if not match or match[1] not in TITLES:
            raise ValueError(image)
        with image.open("rb") as stream:
            header = stream.read(24)
        if header[:8] != b"\x89PNG\r\n\x1a\n" or struct.unpack(">II", header[16:]) != (854, 480):
            raise ValueError(image)
        pair = result.setdefault(match[1], {}).setdefault(int(match[3]), {})
        pair[match[2]] = image.name
    if result.keys() != TITLES.keys():
        raise ValueError(TITLES.keys() ^ result.keys())
    for name, times in result.items():
        for ms, pair in times.items():
            if pair.keys() != {"Left", "Right"}:
                raise ValueError((name, ms))
    return result


def index(frames):
    """在外部复核页并排引用未修改的 PNG，按动作和时钟选择帧。"""
    data = inspect(frames)
    count = sum(map(len, data.values()))
    links = []
    sections = []
    for label, text in TITLES.items():
        title = ("贝亚娜 · " if label.startswith("teana-") else "") + text
        times = data[label]
        links.append(f'<a href="#{label}">{title}</a>')
        figures = []
        for ms, pair in sorted(times.items()):
            images = "".join(
                f'<a href="{name}"><img width="854" height="480" loading="lazy" alt="{side} {ms} ms" src="{name}"></a>'
                for side, file in [("向左", pair["Left"]), ("向右", pair["Right"])]
                for name in [frames.name + "/" + file]
            )
            figures.append(f'<figure><figcaption>{ms} ms</figcaption>{images}</figure>')
        sections.append(f'<section id="{label}"><h2>{title} <a href="#top">返回目录</a></h2>{"".join(figures)}</section>')
    document = """<!DOCTYPE html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1"><title>战斗法师 · 宽屏回放</title>
<style>
body{color:#e4edf5;background:#0d141e;font:16px/1.6 system-ui;margin:auto;padding:3vw;max-width:1716px}
h1{margin:0}p,figcaption{color:#a6bdd4}nav{display:grid;grid-template-columns:repeat(auto-fit,minmax(218px,1fr));gap:6px}
a{color:#9bd8ff;text-decoration:none}nav a{background:#162334;padding:8px;border-radius:5px}
a:hover{color:white}h2{margin:2em 0 0;display:flex;justify-content:space-between;align-items:center}
h2 a{font-size:.65em}figure{margin:16px 0;display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:8px}
figcaption{grid-column:1/-1}img{width:100%;height:auto;display:block}
@media(max-width:860px){figure{grid-template-columns:minmax(0,1fr)}}
</style><body id="top"><h1>战斗法师 · 宽屏回放</h1>"""
    document += f"<p>{count * 2} 张原始帧 · 854×480 · 局部重绘和整帧逐像素比较通过。每组先向左，再向右。点击图片查看原图。</p>"
    document += '<nav>' + ''.join(links) + '</nav>' + ''.join(sections) + '</body></html>'
    page = frames.parent / "index.html"
    page.write_text(document, encoding="utf-8")
    print(page, count * 2)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, help="已经按本轮源码编译的 dnf-client --lib 测试执行文件")
    index(replay(parser.parse_args().binary))

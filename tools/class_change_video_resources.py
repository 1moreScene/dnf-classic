"""从 Citris-60 的转职委托和同版 EXE 选择视频、边框与重播按钮。"""
import json

from audio_resources import build as build_audio
from character_resources import ROOT, build, load_sources, sha, write_exact
from exe_disasm import load_pe
from quest_audit import Archive, JOBS, fields, scripts


def prepare(client=None, output=ROOT / "dnf-client"):
    """按 916432、A77007 的原编号选择 AVI，保留原始容器和帧率。"""
    client = client or load_sources()["client"]
    exe, _, _, offset = load_pe(ROOT / "raw-exe/DNF.exe")

    def wide(address):
        """读取同版映像的 UTF-16 资源名。"""
        start = offset(address)
        return exe[start:start + 128].decode("utf-16-le").split("\0")[0]

    pvf = Archive.open(client / "Script.pvf")
    template = wide(0xEBEE38)
    selected = {}
    for quest, text in scripts(pvf, "quest"):
        q = dict(fields(text))
        if q.get("job change quest") != ["1"] or "grow number" not in q:
            continue
        grow = int(q["grow number"][0])
        if grow == -1:
            continue
        job = JOBS.index(q["job"][0][2:-2])
        path = template % (job * 4 + grow)
        selected.setdefault(path, []).append(quest)

    image = "sprite/" + wide(0xEBEFD4).lower()
    build(client, output, {image}, "class-change-video-resources.json", [], "class_change_video")
    # 584B0B 为 CNRDBgmPlayer 的三号分支，AVI 自身没有音轨。
    build_audio(client, output, False, breakables={wide(0xD34E40)}, breakable_group="class-change-video")
    files = []
    for path, quests in sorted(selected.items()):
        raw = (client / path).read_bytes()
        write_exact(output / path, raw)
        files.append(dict(path=path, sha256=sha(raw), quests=quests))
    manifest = dict(schema_version=1, files=files)
    write_exact(output / "class-change-videos.json",
                (json.dumps(manifest, indent=2) + "\n").encode())
    return files


if __name__ == "__main__":
    print(f"已校验转职视频 {len(prepare())} 段")

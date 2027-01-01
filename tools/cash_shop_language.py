"""只读提取当前 Citris.dll 的商城原文替换表，保留完整键、前缀与款式。"""
import hashlib
import json
import struct
from client_language import DLL_HASH, ROOT, decompress, load_pe, load_sources, resource, write_exact


def language(client):
    """67108F54 的定长表优先，6710D0D0 查完整键，6710D19F 允许带款式的前缀。"""
    dll = client / "Citris.dll"
    data, _, _, offset = load_pe(dll)
    if hashlib.sha256(data).hexdigest() != DLL_HASH:
        raise ValueError("Citris.dll version mismatch")

    def wide(address):
        """仅在 UTF-16 码元边界识别终止符。"""
        start = end = offset(address)
        while end + 2 <= len(data):
            if data[end:end + 2] == b"\0\0":
                return data[start:end].decode("utf-16le")
            end += 2
        raise ValueError("unterminated Citris string")

    exact, prefixes, suffixes = {}, {}, {}
    for addr in range(0x67144910, 0x67144F28, 24):
        key, size, _, _, text, _ = struct.unpack_from("<6I", data, offset(addr))
        start = offset(key)
        exact[data[start:start + size].decode("cp949")] = wide(text)
    for addr in range(0x671442F0, 0x67144470, 16):
        key, size, text, _ = struct.unpack_from("<4I", data, offset(addr))
        start = offset(key)
        suffixes[data[start:start + size].decode("cp949")] = wide(text)

    identity, packed = resource(dll, 10, 205)
    raw = decompress(packed)
    count, = struct.unpack_from("<I", raw)
    for pos in struct.unpack_from(f"<{count}I", raw, 4):
        digest, size, units = struct.unpack_from("<IHH", raw, pos)
        key = raw[pos + 8:pos + 8 + size]
        # 671062A5..671062C1 的 FNV-1a 与 67106366 的两字节对齐。
        value = 0x811C9DC5
        for byte in key:
            value = ((value ^ byte) * 0x1000193) & 0xFFFFFFFF
        start = pos + 8 + size + (size & 1)
        end = start + (units & 0x7FFF) * 2
        if value != digest or raw[end:end + 2] != b"\0\0":
            raise ValueError(f"bad Citris language row at {pos}")
        table = prefixes if units & 0x8000 else exact
        table.setdefault(key.decode("cp949"), raw[start:end].decode("utf-16le"))
    # 6710118F..671011C7 以物品编号二分查找 127 号窗的补充帧，帧号占两个字节。
    previews = {}
    for i in range(368):
        item, frame = struct.unpack_from("<IH2x", data, offset(0x671452A8 + 8 * i))
        previews[str(item)] = frame
    if sorted(previews.values()) != list(range(368)):
        raise ValueError("invalid Citris package preview table")
    return dict(exact=exact, prefixes=prefixes, suffixes=suffixes, previews=previews), identity


def produce(client, output):
    """生成可校验的离线词条和来源清单，不依赖运行环境安装 DLL。"""
    table, identity = language(client)
    body = json.dumps(table, ensure_ascii=False, indent=2).encode("utf-8")
    path = "native/cash-shop-zh.json"
    report = dict(schema_version=1, packages=[], source=dict(path="Citris.dll", sha256=DLL_HASH,
                  resource=identity), files=[dict(path=path, sha256=hashlib.sha256(body).hexdigest())])
    write_exact(output / path, body)
    write_exact(output / "cash-shop-language.json", (json.dumps(report, indent=2) + "\n").encode())


if __name__ == "__main__":
    produce(load_sources()["client"], ROOT / "dnf-client")

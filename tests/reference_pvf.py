"""Independent PVF reader/fixture producer for Python verification, not runtime code.

Container layout reference: Citris60-Server/Pvf/Pvf{Reader,Converter}.cs.
Uses OpenSSL-backed cryptography and zlib, independent of Rust AES/CRC crates.
Only the CRC32 Classic format is accepted; no editor-format fallback.
"""
from __future__ import annotations

import hashlib
import struct
import zlib
from pathlib import Path

from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

DEFAULT_KEY = "0" * 32
CITRIS_SHA256 = "5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230"
WIDE_SHA256 = "a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697"


def scene_revisions(source=CITRIS_SHA256):
    """只供未改资源的回归检查。宽屏归档在 patch_scenes 中逐项核对过差异范围。"""
    return {source, WIDE_SHA256} if source == CITRIS_SHA256 else {source}


# 计算指定边界的向上对齐长度。
def align(value: int, unit: int) -> int:
    return (value + unit - 1) & -unit


# 独立调用 OpenSSL 执行 AES-CBC 加解密。
def aes_cbc(data: bytes, key_hex: str, encrypt: bool = False) -> bytes:
    iv = hashlib.md5(key_hex.encode("ascii")).digest()
    cipher = Cipher(algorithms.AES(bytes.fromhex(key_hex)), modes.CBC(iv))
    op = cipher.encryptor() if encrypt else cipher.decryptor()
    return op.update(data) + op.finalize()


# 按 Citris 分块规则处理目录树的外层 AES。
def transform_tree(tree: bytes, key_hex: str, encrypt: bool = False) -> bytes:
    iv_hex = hashlib.md5(key_hex.encode("ascii")).hexdigest().upper()
    chunk = align(len(tree) // (ord(iv_hex[0]) % 20 + 10), 16) or 16
    skip = ord(iv_hex[1]) % 10 + 3
    output = bytearray(tree)
    for index, offset in enumerate(range(0, len(tree), chunk)):
        if index % skip == 0:
            output[offset:offset + chunk] = aes_cbc(tree[offset:offset + chunk], key_hex, encrypt)
    return bytes(output)


# 独立执行 PVF 四字节字的异或和旋转变换。
def words(data: bytes, mask: int, encrypt: bool = False) -> bytes:
    values = struct.unpack(f"<{len(data) // 4}I", data)
    if encrypt:
        values = [(((v << 6) | (v >> 26)) & 0xFFFFFFFF) ^ mask for v in values]
    else:
        values = [((v ^ mask) >> 6) | (((v ^ mask) << 26) & 0xFFFFFFFF) for v in values]
    return struct.pack(f"<{len(values)}I", *values)


class Archive:
    # 解密目录并建立 Python 独立验证所需的条目索引。
    def __init__(self, data: bytes, key_hex: str = DEFAULT_KEY):
        self.data = data
        size = struct.unpack_from("<I", data)[0]
        if 0 < size <= 256:
            self.format = "standard_guid"
            self.guid = data[4:4 + size].decode("ascii")
            self.version, length, key, count = struct.unpack_from("<4I", data, 4 + size)
            tree_start = 20 + size
            tree = data[tree_start:tree_start + length]
            self.body = tree_start + length
        else:
            self.format = "citris_encrypted"
            header = aes_cbc(data[:64], key_hex)
            assert header[32:38] == b"foealg", "Citris magic mismatch"
            size, self.version, length, count, key = struct.unpack_from("<5I", header, 40)
            guid_pad = align(size, 16)
            self.guid = aes_cbc(data[64:64 + guid_pad], key_hex)[:size].rstrip(b"\0").decode("ascii")
            tree_start = 64 + guid_pad
            tree = transform_tree(data[tree_start:tree_start + align(length, 16)], key_hex)[:length]
            self.body = tree_start + align(length, 16)
        tree = words(tree, key)
        assert zlib.crc32(tree, count) == key, "directory CRC mismatch"
        self.entries = []
        cursor = 0
        for _ in range(count):
            number, path_size = struct.unpack_from("<2I", tree, cursor)
            cursor += 8
            name = tree[cursor:cursor + path_size].rstrip(b"\0").decode("cp949")
            cursor += path_size
            size, crc, offset = struct.unpack_from("<3I", tree, cursor)
            cursor += 12
            assert self.body + offset + align(size, 4) <= len(data)
            self.entries.append(dict(number=number, path=name, length=size, crc32=crc, offset=offset))
        assert len(tree) - cursor <= 3 and not any(tree[cursor:])
        self.by_path = {e["path"].replace("\\", "/").lower(): e for e in self.entries}

    # 读取指定虚拟路径的条目并验证完整性。
    def read(self, path: str) -> bytes:
        entry = self.by_path[path.replace("\\", "/").lower().lstrip("/")]
        start = self.body + entry["offset"]
        raw = words(self.data[start:start + align(entry["length"], 4)], entry["crc32"])
        assert zlib.crc32(raw, entry["number"]) == entry["crc32"], path
        return raw[:entry["length"]]

    @classmethod
    # 读取文件并建立归档或资源的内存快照。
    def open(cls, path: Path, key_hex: str = DEFAULT_KEY) -> Archive:
        return cls(path.read_bytes(), key_hex)


# 构造独立的 Classic PVF 测试归档。
def fixture(files: list[tuple[str, bytes]], citris: bool = False, key_hex: str = DEFAULT_KEY) -> bytes:
    tree, body = bytearray(), bytearray()
    for number, (path, raw) in enumerate(files):
        path_bytes = path.encode("cp949")
        padded = raw + bytes(align(len(raw), 4) - len(raw))
        crc = zlib.crc32(padded, number)
        tree += struct.pack("<2I", number, len(path_bytes)) + path_bytes
        tree += struct.pack("<3I", len(raw), crc, len(body))
        body += words(padded, crc, True)
    tree += bytes(align(len(tree), 4) - len(tree))
    key = zlib.crc32(tree, len(files))
    tree = words(tree, key, True)
    guid = b"test-pvf-classic"
    if not citris:
        return struct.pack("<I", len(guid)) + guid + struct.pack("<4I", 1, len(tree), key, len(files)) + tree + body
    header = bytearray(64)
    header[32:38] = b"foealg"
    struct.pack_into("<5I", header, 40, len(guid), 1, len(tree), len(files), key)
    guid += bytes(align(len(guid), 16) - len(guid))
    tree_pad = tree + bytes(align(len(tree), 16) - len(tree))
    return aes_cbc(bytes(header), key_hex, True) + aes_cbc(guid, key_hex, True) + transform_tree(tree_pad, key_hex, True) + body

"""Exercise the Rust executable using independent Python-generated archives."""
from __future__ import annotations

import collections
import hashlib
import json
import os
import re
import struct
import subprocess
import tempfile
import unittest
import zlib
from pathlib import Path

from reference_pvf import Archive, fixture, words
from reference_ani import parse as parse_ani

ROOT = Path(__file__).resolve().parents[1]
BINARY = Path(os.environ.get("PVF_TOOL", ROOT / "target/debug" / ("pvf-tool.exe" if os.name == "nt" else "pvf-tool")))
TOKEN_RE = re.compile(r"(?P<ws>\s+)|(?P<line>//[^\n]*)|(?P<block>/\*[\s\S]*?\*/)|(?P<quoted>`[^`]*`)|(?P<tag>\[[^\]]*\])|(?P<atom>(?:(?!//|/\*)[^\s])+)")


# 执行 Rust 命令并检查预期退出状态和异常输出。
def call(*args: object, ok: bool = True) -> subprocess.CompletedProcess:
    result = subprocess.run([str(BINARY), *map(str, args)], capture_output=True, timeout=120)
    if ok and result.returncode:
        raise AssertionError(result.stderr.decode("utf-8", errors="replace"))
    if not ok:
        assert result.returncode != 0, f"unexpected success: {args}"
        assert b"panicked" not in result.stderr, result.stderr
    return result


# 独立判断条目的编码及内容分类。
def decode(raw: bytes) -> tuple[str, str | None]:
    if not raw:
        return "empty", None
    for bom, encoding in ((b"\xef\xbb\xbf", "utf-8"), (b"\xff\xfe", "utf-16le"), (b"\xfe\xff", "utf-16be")):
        if raw.startswith(bom):
            try:
                return "text_lexed", raw[len(bom):].decode(encoding)
            except UnicodeError:
                return "undecodable_text", None
    if any(byte < 32 and byte not in (9, 10, 13) for byte in raw):
        return "binary_not_parsed", None
    try:
        return "text_lexed", raw.decode("cp949")
    except UnicodeError:
        try:
            return "text_lexed", raw.decode("utf-8")
        except UnicodeError:
            return "undecodable_text", None


# 使用正则表达式独立统计脚本标签及位置。
def tags(text: str) -> tuple[list[tuple[str, int, int]], bool]:
    """Regex-based verifier; does not call or reimplement the Rust state machine."""
    found = []
    cursor = 0
    for match in TOKEN_RE.finditer(text):
        if match.start() != cursor:
            return found, True
        # The atom branch must not consume unterminated quoted/tag/comment input.
        if match.lastgroup == "atom" and match.group().startswith(("`", "[", "/*")):
            return found, True
        if match.lastgroup == "tag":
            found.append((match.group(), text.count("\n", 0, match.start()) + 1,
                          len(text[:match.start()].encode("utf-8"))))
        cursor = match.end()
    return found, cursor != len(text)


class ToolTests(unittest.TestCase):
    # 为每项测试创建隔离的临时目录。
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.folder = Path(self.temp.name)

    # 将测试内容封装成独立构造的 PVF。
    def archive(self, files, citris=False, key="0" * 32):
        path = self.folder / "test.pvf"
        path.write_bytes(fixture(files, citris, key))
        return path

    # 验证 both headers and every alignment 对应的归档行为及错误处理。
    def test_both_headers_and_every_alignment(self):
        files = [(f"test/{i}.dat", bytes(range(i))) for i in range(13)]
        for encrypted in (False, True):
            with self.subTest(citris=encrypted):
                path = self.archive(files, encrypted)
                info = json.loads(call("info", path).stdout)
                self.assertEqual(info["format"], "citris_encrypted" if encrypted else "standard_guid")
                self.assertEqual(json.loads(call("verify", path).stdout)["verified_entries"], len(files))
                for index, (name, expected) in enumerate(files):
                    output = self.folder / f"{encrypted}-{index}.out"
                    call("extract", path, name, output)
                    self.assertEqual(output.read_bytes(), expected)

    # 验证 chunked aes and key spelling 对应的归档行为及错误处理。
    def test_chunked_aes_and_key_spelling(self):
        files = [(f"script/{i:04}.etc", f"[number]\n{i}".encode()) for i in range(200)]
        for key in ("0" * 32, "0123456789ABCDEF0123456789ABCDEF", "0123456789abcdef0123456789abcdef"):
            path = self.archive(files, True, key)
            self.assertEqual(json.loads(call("--key-hex", key, "verify", path).stdout)["verified_entries"], 200)
            self.assertIn(b"incorrect", call("--key-hex", "f" * 32, "info", path, ok=False).stderr)

    # 验证 cp949 paths case normalization and no overwrite 对应的归档行为及错误处理。
    def test_cp949_paths_case_normalization_and_no_overwrite(self):
        path = self.archive([("Folder/테스트.CHR", "[name] `한글`".encode("cp949"))])
        result = call("read", path, r"/FOLDER\테스트.chr").stdout.decode("utf-8")
        self.assertEqual(result, "[name] `한글`")
        listed = json.loads(call("list", path, "FOLDER/").stdout)
        self.assertEqual(listed[0]["path"], "Folder/테스트.CHR")
        output = self.folder / "existing"
        output.write_bytes(b"keep")
        call("extract", path, "folder/테스트.chr", output, ok=False)
        self.assertEqual(output.read_bytes(), b"keep")
        call("extract", path, "not-found", self.folder / "missing", ok=False)
        self.assertFalse((self.folder / "missing").exists())

    # 验证 text encodings and binary rejection 对应的归档行为及错误处理。
    def test_text_encodings_and_binary_rejection(self):
        content = "[name] `한글`\n"
        encodings = [("cp949", b""), ("utf-8", b"\xef\xbb\xbf"), ("utf-16le", b"\xff\xfe"), ("utf-16be", b"\xfe\xff")]
        for encoding, bom in encodings:
            path = self.archive([("test.chr", bom + content.encode(encoding))])
            self.assertEqual(call("read", path, "test.chr").stdout.decode("utf-8"), content)
        path = self.archive([("binary.ani", b"\x01\0\x02\0"), ("bad.chr", b"[name] `\xff`"), ("utf8.chr", "[name] `★`".encode())])
        call("read", path, "binary.ani", ok=False)
        call("read", path, "bad.chr", ok=False)
        self.assertEqual(call("read", path, "utf8.chr").stdout.decode(), "[name] `★`")

    # 验证 comments strings tags and exact offsets 对应的归档行为及错误处理。
    def test_comments_strings_tags_and_exact_offsets(self):
        text = "// [ignored]\r\n[name] `한글 [not a tag]` /* [ignored] */\n[custom tag] <7::key>\n[/custom tag] -2 1.25\n"
        path = self.archive([("test.chr", text.encode("cp949"))])
        output = json.loads(call("tokens", path, "test.chr").stdout)
        actual = output["tokens"]
        observed = [(t["value"], t["line"], t["utf8_start"]) for t in actual if t["kind"] == "tag"]
        expected, error = tags(text)
        self.assertFalse(error)
        self.assertEqual(observed, expected)
        for token in actual:
            self.assertEqual(text.encode()[token["utf8_start"]:token["utf8_end"]].decode(), token["value"])
        self.assertIn("<7::key>", [t["value"] for t in actual])

    # 验证 lexical errors are reported 对应的归档行为及错误处理。
    def test_lexical_errors_are_reported(self):
        for suffix in ("`unfinished", "[unfinished", "/* unfinished"):
            path = self.archive([("bad.chr", ("[valid]\n" + suffix).encode())])
            self.assertIn(b"line 2", call("tokens", path, "bad.chr", ok=False).stderr)
            output = self.folder / "report"
            result = json.loads(call("inventory", path, output).stdout)
            self.assertEqual(result["lexical_error_files"], 1)
            report = json.loads((output / "inventory.json").read_text(encoding="utf-8"))
            self.assertEqual(report["types"][".chr"]["tags"]["[valid]"]["occurrences"], 1)

    # 验证 inventory is complete and reproducible 对应的归档行为及错误处理。
    def test_inventory_is_complete_and_reproducible(self):
        files = [("one.chr", b"[A] 1\n[A] 2\n`[enum]`\n[/A]"), ("two.chr", b"[A] 4"),
                 ("strings.str", b"key>[prose]\n"), ("notes.txt", b"[example]"), ("empty.lst", b""), ("binary.ani", b"\0\1")]
        path = self.archive(files, True)
        output = self.folder / "report"
        call("inventory", path, output)
        before = {p.relative_to(output): p.read_bytes() for p in output.rglob("*") if p.is_file()}
        call("inventory", path, output)
        self.assertEqual(before, {p.relative_to(output): p.read_bytes() for p in output.rglob("*") if p.is_file()})
        report = json.loads((output / "inventory.json").read_text(encoding="utf-8"))
        self.assertEqual(report["verified_entries"], 6)
        self.assertEqual(report["unique_text_tags"], 2)
        self.assertEqual(report["types"][".chr"]["tags"]["[A]"]["files"], 2)
        self.assertEqual(report["types"][".chr"]["tags"]["[A]"]["occurrences"], 3)
        self.assertEqual(report["types"][".str"]["content"], {"text_not_script": 1})
        self.assertEqual(report["types"][".txt"]["tags"], {})

    # 验证 crc corruption and truncation fail 对应的归档行为及错误处理。
    def test_crc_corruption_and_truncation_fail(self):
        original = fixture([("test.chr", b"[name] `test`")])
        for at in (40, len(original) - 1):
            damaged = bytearray(original)
            damaged[at] ^= 1
            path = self.folder / "bad.pvf"
            path.write_bytes(damaged)
            self.assertIn(b"CRC32", call("verify", path, ok=False).stderr)
        for end in (0, 1, 19, 24, len(original) - 1):
            path.write_bytes(original[:end])
            call("verify", path, ok=False)

    # 验证 duplicate paths invalid keys and hostile headers fail 对应的归档行为及错误处理。
    def test_duplicate_paths_invalid_keys_and_hostile_headers_fail(self):
        path = self.archive([("Test.chr", b"a"), ("test.CHR", b"b")])
        self.assertIn(b"duplicate", call("info", path, ok=False).stderr)
        for key in ("1", "z" * 32, "+1" * 16, "한" * 32):
            call("--key-hex", key, "info", path, ok=False)
        original = bytearray(fixture([("test.chr", b"a")]))
        meta = 4 + struct.unpack_from("<I", original)[0]
        for field in (meta + 4, meta + 12):
            data = bytearray(original)
            struct.pack_into("<I", data, field, 0xFFFFFFFF)
            path.write_bytes(data)
            call("verify", path, ok=False)

    # 验证 out of range entry with valid directory crc fails 对应的归档行为及错误处理。
    def test_out_of_range_entry_with_valid_directory_crc_fails(self):
        raw = bytearray(fixture([("test.chr", b"a")]))
        meta = 4 + struct.unpack_from("<I", raw)[0]
        _, size, crc, count = struct.unpack_from("<4I", raw, meta)
        start = meta + 16
        tree = bytearray(words(raw[start:start + size], crc))
        # path record: number + path length + path + length + crc + offset
        struct.pack_into("<I", tree, 8 + len("test.chr") + 8, 0xFFFFFFFF)
        new_crc = zlib.crc32(tree, count)
        struct.pack_into("<I", raw, meta + 8, new_crc)
        raw[start:start + size] = words(tree, new_crc, True)
        path = self.folder / "bad.pvf"
        path.write_bytes(raw)
        self.assertIn(b"truncated", call("info", path, ok=False).stderr)

    # 验证 bad arguments fail 对应的归档行为及错误处理。
    def test_bad_arguments_fail(self):
        path = self.archive([("one.chr", b"a")])
        for args in (("unknown", path), ("read", path), ("verify", path, "extra"), ("info", "missing.pvf")):
            call(*args, ok=False)


class RealArchiveTests(unittest.TestCase):
    @classmethod
    # 只在显式提供真实 PVF 时启用全量资源验证。
    def setUpClass(cls):
        cls.archive_path = Path(os.environ["CITRIS_TEST_PVF"]) if "CITRIS_TEST_PVF" in os.environ else None
        if cls.archive_path is None:
            raise unittest.SkipTest("Set CITRIS_TEST_PVF to explicitly enable real-archive verification")

    # 验证 all entries and all tag counts match independent python 对应的归档行为及错误处理。
    def test_all_entries_and_all_tag_counts_match_independent_python(self):
        reference = Archive.open(self.archive_path)
        report = json.loads((ROOT / "docs/pvf-script/generated/inventory.json").read_text(encoding="utf-8"))
        self.assertEqual(hashlib.sha256(reference.data).hexdigest(), report["archive_sha256"])
        self.assertEqual(len(reference.entries), report["verified_entries"])
        content_digest = hashlib.sha256()
        type_counts = collections.Counter()
        tag_occurrences = collections.defaultdict(collections.Counter)
        tag_files = collections.defaultdict(collections.Counter)
        content_counts = collections.defaultdict(collections.Counter)
        bad_lex = []
        ani_digest = hashlib.sha256()
        ani_errors = []
        ani_files = ani_parsed = ani_frames = 0
        ani_tags = collections.Counter()
        ani_tag_files = collections.Counter()
        for entry in reference.entries:
            path = entry["path"]
            raw = reference.read(path)  # independent CRC check, including binary/empty files
            encoded_path = path.encode("utf-8")
            content_digest.update(struct.pack("<I", len(encoded_path)) + encoded_path)
            content_digest.update(struct.pack("<2I", entry["number"], entry["length"]))
            content_digest.update(hashlib.sha256(raw).digest())
            name = path.rsplit("/", 1)[-1]
            ext = "." + name.rsplit(".", 1)[-1].lower() if "." in name else "(no extension)"
            type_counts[ext] += 1
            kind, text = decode(raw)
            if kind == "text_lexed" and ext in (".str", ".txt", ".log"):
                kind = "text_not_script"
            if kind == "binary_not_parsed" and ext == ".ani":
                ani_files += 1
                try:
                    animation = parse_ani(raw)
                except ValueError:
                    ani_errors.append(path)
                    kind = "binary_ani_error"
                else:
                    kind = "binary_ani_parsed"
                    ani_parsed += 1
                    ani_frames += len(animation["frames"])
                    canonical = json.dumps(animation, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
                    ani_digest.update(struct.pack("<I", len(encoded_path)) + encoded_path + hashlib.sha256(canonical).digest())
                    records = [("global", p) for p in animation["global_parameters"]]
                    for frame in animation["frames"]:
                        records.extend(("box", p) for p in frame["boxes"])
                        records.extend(("frame", p) for p in frame["parameters"])
                    keys = [f"{scope}:{p['code']}" for scope, p in records]
                    ani_tags.update(keys)
                    ani_tag_files.update(set(keys))
            content_counts[ext][kind] += 1
            if kind == "text_lexed":
                found, error = tags(text)
                names = [value for value, _, _ in found]
                tag_occurrences[ext].update(names)
                tag_files[ext].update(set(names))
                if error:
                    bad_lex.append(path)
        self.assertEqual(content_digest.hexdigest(), report["entry_content_sha256"])
        ani = report["binary_ani"]
        self.assertEqual((ani_files, ani_parsed, ani_frames), (ani["files"], ani["parsed_files"], ani["frames"]))
        self.assertEqual(ani_digest.hexdigest(), ani["model_sha256"])
        self.assertEqual(sorted(ani_errors), sorted(e["path"] for e in ani["errors"]))
        self.assertEqual(dict(ani_tags), {k: v["occurrences"] for k, v in ani["tags"].items()})
        self.assertEqual(dict(ani_tag_files), {k: v["files"] for k, v in ani["tags"].items()})
        self.assertEqual(dict(type_counts), {ext: t["files"] for ext, t in report["types"].items()})
        for ext, data in report["types"].items():
            with self.subTest(extension=ext):
                self.assertEqual(dict(content_counts[ext]), data["content"])
                self.assertEqual(dict(tag_occurrences[ext]), {tag: x["occurrences"] for tag, x in data["tags"].items()})
                self.assertEqual(dict(tag_files[ext]), {tag: x["files"] for tag, x in data["tags"].items()})
        self.assertEqual(sorted(bad_lex), sorted(x["path"] for x in report["issues"] if x["kind"] == "lexical_error"))
        call("info", self.archive_path.parent / "ChannelScript.pvf", ok=False)


if __name__ == "__main__":
    unittest.main(verbosity=2)

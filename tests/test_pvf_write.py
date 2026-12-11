"""独立验证 PVF 原格式替换写回，不启动或修改原客户端。"""
import json
import hashlib
import tempfile
import unittest
from pathlib import Path
from reference_pvf import Archive, fixture, words, align
from test_pvf import call, ROOT


class PvfWriteTests(unittest.TestCase):
    """检查标准头、Citris 外层、正文移动、未改条目和真实归档。"""
    def setUp(self):
        """为每次替换创建独立输入输出。"""
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)

    def test_all_alignment_headers_and_key_case(self):
        """长度增减、空条目和非零密钥文本大小写均保持同种封装。"""
        files = [("a.ui", b"original"), ("empty.ui", b""), ("c.bin", bytes(range(19)))]
        for citris, key in [(False,"0"*32), (True,"0"*32), (True,"aBcDef0123456789aBcDef0123456789")]:
            raw = fixture(files, citris, key)
            source = self.root / "source.pvf"
            source.write_bytes(raw)
            for length in range(9):
                body = bytes(range(length))
                new = self.root / "input"
                new.write_bytes(body)
                output = self.root / f"{citris}-{key[0]}-{length}.pvf"
                call("--key-hex", key, "replace", source, "A.UI", new, output)
                result = Archive.open(output,key)
                self.assertEqual(result.format,"citris_encrypted" if citris else "standard_guid")
                self.assertEqual((result.guid,result.version),(Archive(raw,key).guid,1))
                self.assertEqual(result.read("a.ui"),body)
                for path,data in files[1:]: self.assertEqual(result.read(path),data)
                before=Archive(raw,key)
                for path,_ in files[1:]:
                    a,b=before.by_path[path],result.by_path[path]
                    self.assertEqual(raw[before.body+a["offset"]:before.body+a["offset"]+align(a["length"],4)],
                                     result.data[result.body+b["offset"]:result.body+b["offset"]+align(b["length"],4)])

    def test_noop_identical_and_existing_output_protected(self):
        """相同内容替换要求整个 PVF 字节一致，已有目标不得覆盖。"""
        source=self.root/"source.pvf";new=self.root/"input";output=self.root/"out.pvf"
        raw=fixture([("a.ui",b"same")],True);source.write_bytes(raw);new.write_bytes(b"same")
        call("replace",source,"a.ui",new,output)
        self.assertEqual(output.read_bytes(),raw)
        call("replace",source,"a.ui",new,output,ok=False)
        self.assertEqual(output.read_bytes(),raw)
        call("replace",source,"missing.ui",new,self.root/"missing.pvf",ok=False)

    def test_reject_crc_error_in_unrelated_entry(self):
        """未替换条目损坏时也不能产生一个看似有效的新归档。"""
        source=self.root/"source.pvf";new=self.root/"input";output=self.root/"out.pvf"
        raw=bytearray(fixture([("a.ui",b"a"),("b.ui",b"b")],True));raw[-1]^=1
        source.write_bytes(raw);new.write_bytes(b"new")
        call("replace",source,"a.ui",new,output,ok=False)
        self.assertFalse(output.exists())

    def test_real_pvf_write_and_all_entries_compare(self):
        """真实归档修改一个 UI 后，比对全部 140175 个条目的正文和身份。"""
        source=ROOT/"dnf-client/Script.pvf"
        if not source.exists():self.skipTest("local client bundle unavailable")
        before=Archive.open(source);path="ui/simpleid/simpleidmylimitpopup.ui"
        new=self.root/"input";expected=before.read(path)+b"\r\n// PVF write verification\r\n";new.write_bytes(expected)
        output=self.root/"out.pvf";call("replace",source,path,new,output)
        after=Archive.open(output)
        self.assertEqual((before.guid,before.version,before.format),(after.guid,after.version,after.format))
        for a,b in zip(before.entries,after.entries,strict=True):
            self.assertEqual((a["number"],a["path"]),(b["number"],b["path"]))
            self.assertEqual(after.read(b["path"]),expected if a["path"]==path else before.read(a["path"]))


if __name__ == "__main__":
    unittest.main(verbosity=2)

"""鸿蒙工程生成、签名输入及实际安装包检查。通过 DNF_TEST_HAP 追加完整产物复核。"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import package_ohos as hap
import ohos_sdk


class HarmonyPackage(unittest.TestCase):
    """覆盖两个 SDK 入口以及禁止向调试包带入的本机配置。"""

    def setUp(self):
        """每次用独立工程，保证脚本不修改源码里的包名、版本和设备类型。"""
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)

    def test_projects(self):
        """对比独立 API 20 和 DevEco SDK 的产品配置，公共应用入口必须一致。"""
        for huawei in (False, True):
            root = self.root / str(huawei)
            entry = hap.project(root, huawei)
            module = json.loads((entry / "src/main/module.json5").read_bytes())["module"]
            product = json.loads((root / "build-profile.json5").read_bytes())["app"]["products"][0]
            self.assertEqual(product["runtimeOS"], "HarmonyOS" if huawei else "OpenHarmony")
            self.assertEqual(module["deviceTypes"][0], "phone" if huawei else "default")
            self.assertEqual(module["abilities"][0]["name"], module["mainElement"])
            self.assertEqual({p["name"] for p in module["requestPermissions"]},
                             {"ohos.permission.INTERNET", "ohos.permission.VIBRATE"})
            self.assertTrue((entry / "oh_modules" / hap.LIB / "index.d.ts").is_file())
            sdk = root / ("sdk/default/openharmony" if huawei else "20")
            clang = sdk / "native/llvm/bin/clang.exe"
            clang.parent.mkdir(parents=True)
            clang.touch()
            self.assertEqual(ohos_sdk.sdk_directory(root), (sdk, huawei))

    def test_connection(self):
        """拒绝模拟器字段、不可连接地址、空证书及非证书正文。"""
        config = self.root / "config.json"
        for address, ca, extra in [
                ("127.0.0.1:1", [1], {"emulator_host": "10.0.2.2"}),
                ("0.0.0.0:1234", [1], {}), ("127.0.0.1:0", [1], {}),
                ("127.0.0.1:1", [], {}), ("127.0.0.1:1", [1], {})]:
            config.write_text(json.dumps(dict(address=address, ca_der=ca, **extra)), "utf8")
            with self.assertRaises((ValueError, OSError)):
                hap.connection(config)

    def test_archive(self):
        """模拟小归档，检查错包、正文变化、漏资源和额外动态库均会中断发布。"""
        root = self.root / "dnf-client"
        root.mkdir()
        (root / "Script.pvf").write_bytes(b"pvf")
        lib = self.root / hap.LIB
        lib.write_bytes(b"library")
        output = self.root / "test.hap"
        manifest = dict(app=dict(bundleName="org.dnfclassic.client", compileSdkType="OpenHarmony"),
                        module=dict(mainElement="EntryAbility"))
        data = {"module.json": json.dumps(manifest), "resources.index": b"index",
                "ets/modules.abc": b"abc", hap.LIB_ENTRY: b"library", hap.ASSETS + "Script.pvf": b"pvf"}
        for changed in [{}, {hap.LIB_ENTRY: b"other"}, {"libs/x86_64/other.so": b"x"},
                        {hap.ASSETS + "Script.pvf": None}, {hap.ASSETS + "DNF.cfg": b"secret"},
                        {"module.json": json.dumps(dict(manifest, module=dict(mainElement="other")))}]:
            with ZipFile(output, "w") as z:
                for key, value in (data | changed).items():
                    if value is not None:
                        z.writestr(key, value)
            if changed:
                with self.assertRaises(ValueError):
                    hap.verify(output, root, lib)
            else:
                hap.verify(output, root, lib)

    def test_sign_failure(self):
        """模拟 SDK 拒绝签名，检查异常、进程参数和工作目录都不泄露密码。"""
        config = self.root / "sign.json"
        material = dict(keyAlias="alias", keystoreFile="app.p12", appCertFile="app.cer", profileFile="app.p7b")
        for name in ("app.p12", "app.cer", "app.p7b"):
            (self.root / name).touch()
        config.write_text(json.dumps(material), "utf8")
        secret = "test-only password"
        with patch.dict(os.environ, DNF_OHOS_STORE_PASSWORD=secret), \
             patch.object(subprocess, "run", return_value=subprocess.CompletedProcess([], 1)) as run:
            with self.assertRaises(RuntimeError) as raised:
                hap.sign(self.root, self.root / "a.hap", hap.signing_material(config), self.root)
            self.assertNotIn(secret, str(raised.exception))
            self.assertNotIn(secret, str(run.call_args))
            args = run.call_args.args[0][1]
            self.assertFalse(Path(args[1:]).exists())

    @unittest.skipUnless(os.environ.get("DNF_TEST_HAP"), "未指定实测 HAP")
    def test_built_package(self):
        """独立重建发布资源，核对真实归档和原生库，并反汇编 Ark 字节码确认加载该模块。"""
        output = Path(os.environ["DNF_TEST_HAP"])
        sdk, _, _ = ohos_sdk.get_sdk(None)
        with ZipFile(output) as z:
            lib = Path(z.extract(hap.LIB_ENTRY, self.root))
            abc = Path(z.extract("ets/modules.abc", self.root))
            self.assertIn(hap.ASSETS + "Script.pvf", z.namelist())
            self.assertNotIn("classes.dex", z.namelist())
            self.assertNotIn("AndroidManifest.xml", z.namelist())
        hap.verify_native(sdk / "native/llvm/bin", lib)
        text = self.root / "ark.txt"
        subprocess.run([sdk / "toolchains/ark_disasm.exe", abc, text], check=True)
        self.assertIn("org.dnfclassic.client/entry/dnf_client", text.read_text("utf8"))
        assets = self.root / "assets"
        hap.stage_resources(assets, False)
        config = Path(os.environ.get("DNF_TEST_CONNECTION", hap.WORK / "connection.json"))
        (assets / "native/connection.json").write_text(hap.connection(config), "utf8")
        hap.verify(output, assets, lib)


if __name__ == "__main__":
    unittest.main()

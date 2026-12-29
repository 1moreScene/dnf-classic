"""只用本机已核对摘要的完整 Citris60-Server 源码，复查原扣量及冷却；不启动其主程序或网络。"""
from pathlib import Path
import json
import os
import shutil
import subprocess
import tempfile
import unittest
from zipfile import ZipFile

from test_fighter_brawler import Archive, CLIENT, OUT, digest

SOURCE = Path(os.getenv('CITRIS_SERVER_ZIP', 'D:/BaiduNetdiskDownload/Citris60-Server-src-20261206.zip'))
SHA = '3497186c618c97bdc7f6fb47dbaccb1b5cde2e0cb1bda05854ba6ab55bfcf54d'
PROJECT = """<Project Sdk="Microsoft.NET.Sdk">
<PropertyGroup>
  <TargetFramework>net11.0-windows</TargetFramework>
  <OutputType>Exe</OutputType>
  <UseWindowsForms>true</UseWindowsForms>
  <StartupObject>CheckThrows</StartupObject>
  <ImplicitUsings>enable</ImplicitUsings>
  <AllowUnsafeBlocks>true</AllowUnsafeBlocks>
  <Nullable>enable</Nullable>
  <NuGetAudit>false</NuGetAudit>
  <UseAppHost>false</UseAppHost>
</PropertyGroup>
<ItemGroup><PackageReference Include="Microsoft.Data.Sqlite" Version="10.0.9" /></ItemGroup>
</Project>"""
HARNESS = r'''
using Citris60.Server;
using Microsoft.Data.Sqlite;
using System.Text.Json;

class CheckThrows {
    /// 在独立目录创建参考服的完整表。手动准备测试行，只调用原规则、冷却与数据库方法。
    public static void Main() {
        using var services = new GameServices(new ServerConfig());
        if (!services.Characters.Open("test.sqlite")) throw new Exception("临时表创建失败");
        using var db = new SqliteConnection("Data Source=test.sqlite;Pooling=False;Foreign Keys=True");
        db.Open();
        using var setup = db.CreateCommand();
        setup.CommandText = """
            INSERT INTO accounts(account_name) VALUES('throw');
            INSERT INTO characters(account_id,slot_index,name,job,grow_type,level) VALUES(1,0,'throw',1,3,60);
            INSERT INTO character_items(character_id,item_space,slot_index,item_key,item_count)
              VALUES(1,0,3,6001,1),(1,0,41,6001,2);
            """;
        setup.ExecuteNonQuery();
        var r = ConsumableRules.ReadConsumableRule(File.ReadAllText("disk.stk"));
        if (!r.Valid || r.HasCoolGroup || r.CoolTime != 3000 || r.MinimumLevel != 12)
            throw new Exception("参考服没有正常解析飞盘");
        var rows = new List<object>();
        // 每一步都用第二连接查提交结果。槽号 3 的末件删除后，槽号 41 仍共用相同编号的冷却。
        void Take(ushort slot, uint count) {
            bool ok = services.ConsumeWithCooldown(1,slot,6001,count,6001,r.CoolTime,r);
            using var q = db.CreateCommand();
            q.CommandText = "SELECT slot_index,item_count FROM character_items WHERE item_key=6001 ORDER BY slot_index";
            using var reader = q.ExecuteReader();
            var bag = new List<int[]>();
            while (reader.Read()) bag.Add([reader.GetInt32(0), reader.GetInt32(1)]);
            rows.Add(new { slot, count, ok, bag });
        }
        Take(3,2);
        Take(3,1);
        Take(41,2);
        Thread.Sleep((int)r.CoolTime);
        Take(41,2);
        using var timed = db.CreateCommand();
        timed.CommandText = "SELECT count(*) FROM character_timed_items";
        if (Convert.ToInt64(timed.ExecuteScalar()) != 0) throw new Exception("不应登记限时道具");
        File.WriteAllText("rows.json",JsonSerializer.Serialize(rows));
    }
}
'''


class ReferenceServer(unittest.TestCase):
    """独立的参考服方法实跑，不替换 Rust 频道链路。"""

    def test_actual_debit(self):
        """原组件不改一行。仅用本机缓存的 SDK、SQLite 依赖和新测试入口代替原启动工程。"""
        if not SOURCE.exists() or not shutil.which('dotnet') or os.name != 'nt':
            self.skipTest('本机需完整源码包与 Windows .NET SDK')
        self.assertEqual(digest(SOURCE), SHA)
        pvf = Archive.open(CLIENT / 'Script.pvf')
        with tempfile.TemporaryDirectory(prefix='brawler-ref-') as tmp:
            work = Path(tmp)
            with ZipFile(SOURCE) as z:
                for name in z.namelist():
                    if name.startswith('Citris60-Server/src/Citris60.Server/') and name.endswith('.cs'):
                        z.extract(name, work)
            (work / 'disk.stk').write_bytes(pvf.read('stackable/throw/w_disk1.stk'))
            (work / 'CheckThrows.cs').write_text(HARNESS, encoding='utf8')
            (work / 'CheckThrows.csproj').write_text(PROJECT, encoding='utf8')
            (work / 'NuGet.Config').write_text('<configuration><packageSources><clear/></packageSources></configuration>')
            env = dict(os.environ, DOTNET_CLI_TELEMETRY_OPTOUT='1', DOTNET_CLI_WORKLOAD_UPDATE_NOTIFY_DISABLE='1')
            for args in [('build', '--nologo', '-v:q', '--configfile', 'NuGet.Config'),
                         ('bin/Debug/net11.0-windows/CheckThrows.dll',)]:
                run = subprocess.run(['dotnet', *args], env=env, cwd=work, stdout=subprocess.PIPE,
                                     stderr=subprocess.STDOUT, timeout=120)
                self.assertEqual(run.returncode, 0, run.stdout.decode('utf8', 'replace')[-2300:])
            rows = json.loads((work / 'rows.json').read_text('utf8'))
            self.assertEqual([(r['ok'], r['bag']) for r in rows], [
                (False, [[3, 1], [41, 2]]), (True, [[41, 2]]), (False, [[41, 2]]), (True, [[41, 1]])])
            OUT.mkdir(parents=True, exist_ok=True)
            (OUT / 'reference-server.json').write_text(json.dumps(dict(sha256=SHA, rows=rows), indent=2), encoding='utf8')


if __name__ == '__main__':
    unittest.main()

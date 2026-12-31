"""第二次横查。补测实际 13h、05h 和 15h 的先后，保持开工版原有入口。"""
from unittest.mock import patch
import phase7
import probe_paths as probes

MODULES = {'device_hit': probes.DEVICES, 'kalla': probes.KALLA}

if __name__=='__main__':
    with patch.dict(phase7.MODULES, MODULES):
        phase7.main()

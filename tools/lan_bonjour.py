"""在 Mac 上启用或刷新局域网入口，手机只保存 Bonjour 主机名、端口和公开 CA。"""
from __future__ import annotations

import argparse
import ipaddress
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from deploy.ubuntu.install import certificates

PRIVATE_NETWORKS = tuple(map(ipaddress.IPv4Network, ('10.0.0.0/8', '172.16.0.0/12', '192.168.0.0/16')))


def local_name() -> str:
    """读取 macOS 在局域网发布的主机名，排除任意域名和无效标签。"""
    label = subprocess.check_output(['/usr/sbin/scutil', '--get', 'LocalHostName'],
                                    text=True, timeout=5).strip()
    if not re.fullmatch(r'[A-Za-z0-9-]{1,63}', label) or label.startswith('-') or label.endswith('-'):
        raise ValueError('Mac 本地主机名无效')
    return label + '.local'


def lan_address() -> str | None:
    """按系统的网络顺序检查 Wi-Fi 和有线网卡，跳过 VPN、回环、链路本地及公网地址。"""
    state = subprocess.check_output(['/usr/sbin/scutil', '--nwi'], text=True, timeout=5)
    for interface in dict.fromkeys(re.findall(r'^\s*(en[0-9]+)\s*:', state, re.MULTILINE)):
        result = subprocess.run(['/usr/sbin/ipconfig', 'getifaddr', interface],
                                text=True, capture_output=True, timeout=5)
        if result.returncode:
            continue
        ip = ipaddress.IPv4Address(result.stdout.strip())
        if any(ip in net for net in PRIVATE_NETWORKS):
            return str(ip)
    return None


def replace_file(path: Path, data: bytes) -> None:
    """在同一目录内原子替换，避免读取半份证书或配置。"""
    temp = tempfile.NamedTemporaryFile(dir=path.parent, delete=False)
    try:
        with temp:
            temp.write(data)
        os.replace(temp.name, path)
    finally:
        Path(temp.name).unlink(missing_ok=True)


def prepare(directory: Path, enable: bool) -> str | None:
    """沿用原局域网 CA 和私钥，换网时只更新服务证书，随包配置保持不变。"""
    profile = directory / 'connection.json'
    data = json.loads(profile.read_bytes())
    host, port = data['address'].rsplit(':', 1)
    if not port.isdecimal() or not 0 < int(port) <= 65535:
        raise ValueError('局域网端口无效')
    ca = (directory / 'ca.der').read_bytes()
    if list(ca) != data['ca_der']:
        raise ValueError('局域网证书与手机配置不匹配')
    name = local_name()
    if host != name and not enable:
        raise ValueError(f'Mac 本地主机名已更改，请恢复为 {host} 或重新配置手机')
    ip = lan_address()
    if not ip:
        return None
    cert = certificates(directory, ip, dns_name=name)['server.der']
    if cert != (directory / 'server.der').read_bytes():
        replace_file(directory / 'server.der', cert)
    if enable:
        public = dict(address=f'{name}:{port}', ca_der=list(ca))
        replace_file(profile, (json.dumps(public, separators=(',', ':')) + '\n').encode())
    return f'{ip}:{port}'


def main() -> None:
    """初次显式启用后，启动器只读取本次可用的监听地址。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--enable', action='store_true', help='将现有局域网配置切换为 Bonjour')
    args = parser.parse_args()
    try:
        endpoint = prepare(ROOT / 'runtime/lan', args.enable)
        if args.enable and not endpoint:
            raise ValueError('未找到可用的局域网 IPv4 地址，未启用 Bonjour')
        print(endpoint or '')
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        parser.error(str(error))


if __name__ == '__main__':
    main()

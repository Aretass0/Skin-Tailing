"""Render a remote player through two isolated Horizon 26.3 LAN clients."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

from PIL import Image

project = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--ctl', required=True, type=Path, help='Pinned 26.3 horizon-ctl')
parser.add_argument('--resources', required=True, type=Path, help='Prepared 26.3 resources')
parser.add_argument('--unmodded-client', type=Path, help='Pinned 26.3 client beside horizon-ctl by default')
parser.add_argument('--sync', action='store_true', help='Test sharing both ways with two patched clients')
parser.add_argument('--client', type=Path, default=project / '.work/horizon-target/debug/horizon-client')
args = parser.parse_args()
ctl = args.ctl.resolve(strict=True)
resources = args.resources.resolve(strict=True)
modded = args.client.resolve(strict=True)
unmodded = (args.unmodded_client or ctl.with_name('horizon-client')).resolve(strict=True)
work = project / '.work'
work.mkdir(exist_ok=True)
root = Path(tempfile.mkdtemp(prefix='lan-smoke-', dir=work))
print(f'LAN test directory: {root}', flush=True)


class Game:
    def __init__(self, temp_name, name, binary, *, share=None, relay=False, launcher_skin=None):
        self.dir = root / temp_name
        self.dir.mkdir()
        self.socket = self.dir / 'game.sock'
        env = os.environ | {
            'HORIZON_HOME': str(self.dir / 'horizon-home'),
            'HORIZON_LAUNCHER_HOME': str(self.dir / 'launcher-home'),
            'XDG_DATA_HOME': str(self.dir / 'data'),
            'XDG_CONFIG_HOME': str(self.dir / 'config-home'),
            'XDG_RUNTIME_DIR': str(self.dir / 'runtime'),
            'HORIZON_LAUNCHER_NO_SELF_UPDATE': '1',
            'HORIZON_NO_AUDIO': '1',
            'RUST_LOG': 'warn',
        }
        if os.environ.get('WAYLAND_DISPLAY') and os.environ.get('XDG_RUNTIME_DIR'):
            env['WAYLAND_DISPLAY'] = str(Path(os.environ['XDG_RUNTIME_DIR']) / os.environ['WAYLAND_DISPLAY'])
        (self.dir / 'runtime').mkdir(mode=0o700)
        if share or relay:
            self.write_sync(share=share, relay=relay)
        if launcher_skin:
            image = self.dir / 'launcher-skin.png'
            Image.new('RGBA', (64, 64), launcher_skin).save(image)
            env['HORIZON_OFFLINE_SKIN'] = str(image)
            env['HORIZON_OFFLINE_SKIN_MODEL'] = 'slim'

        with (self.dir / 'game.log').open('w') as log:
            self.process = subprocess.Popen([
                binary, '--resources', resources, '--game-dir', self.dir, '--offscreen', '--no-pause',
                '--render-distance', '4', '--width', '640', '--height', '400', '--name', name,
                '--control-socket', self.socket,
            ], cwd=self.dir, env=env, stdout=log, stderr=log)
        deadline = time.monotonic() + 120
        while not self.socket.exists():
            if self.process.poll() is not None or time.monotonic() >= deadline:
                if self.process.poll() is None:
                    self.process.terminate()
                    self.process.wait(timeout=10)
                raise RuntimeError(f'Game socket unavailable, see {self.dir / "game.log"}')
            time.sleep(0.2)

    def write_sync(self, *, share=None, relay=False, send=True, local_override=None):
        directory = self.dir / 'config/skin_tailing'
        skins = directory / 'skins'
        skins.mkdir(parents=True, exist_ok=True)
        lines = ['[sync]', f'send = {str(send).lower()}', 'receive = true', f'relay = {str(relay).lower()}']
        if share:
            tmp = skins / 'outgoing-next.png'
            Image.new('RGBA', (64, 64), share).save(tmp)
            tmp.replace(skins / 'outgoing.png')
            lines.extend(['[own]', 'file = "outgoing.png"', 'model = "alex"'])
        if local_override:
            Image.new('RGBA', (64, 64), local_override).save(skins / 'local.png')
            lines.extend(['[name.TailingGuest]', 'file = "local.png"', 'model = "steve"'])
        tmp = directory / 'next.toml'
        tmp.write_text('\n'.join(lines) + '\n')
        tmp.replace(directory / 'skins.toml')

    def call(self, *args):
        result = subprocess.run([ctl, '--socket', self.socket, *map(str, args)], capture_output=True,
                                text=True, check=False, timeout=300)
        if result.returncode:
            raise RuntimeError(f'{args}: {result.stdout} {result.stderr}')
        return json.loads(result.stdout) if result.stdout.strip() else None

    def close(self):
        if self.process.poll() is not None:
            return
        try:
            self.call('quit')
            self.process.wait(timeout=20)
        finally:
            if self.process.poll() is None:
                self.process.terminate()
                self.process.wait(timeout=10)


def pixels(image):
    with Image.open(image) as png:
        width, height = png.size
        rgb = png.crop((width // 4, height // 6, 3 * width // 4, 5 * height // 6)).convert('RGB')
        return (
            sum(r > 90 and b > 90 and min(r, b) > 1.8 * g for r, g, b in rgb.get_flattened_data()),
            sum(g > 90 and g > 2 * max(r, b) for r, g, b in rgb.get_flattened_data()),
        )


def screenshot(game, name):
    image = root / f'{name}.png'
    game.call('screenshot', image)
    color_counts = pixels(image)
    print(name, color_counts, flush=True)
    return color_counts


def expect_image(game, name, test, timeout=20):
    for i in range(timeout):
        result = screenshot(game, name)
        if test(result):
            return
        time.sleep(0.5)
    raise AssertionError((name, result))


host = guest = None
try:
    host = Game('host', 'TailingHost', modded, relay=args.sync,
                launcher_skin=(0, 255, 0, 255) if args.sync else None)
    host.call('open', 'SkinTailingLan', 5, 'creative')
    host.call('wait-for', 'loaded', '--timeout', '240')
    port = host.call('lan', 'open', 0, 'commands')['port']
    guest = Game('guest', 'TailingGuest', modded if args.sync else unmodded)
    guest.call('connect', f'127.0.0.1:{port}', 'TailingGuest')
    guest.call('wait-for', 'loaded', '--timeout', '240')
    host.call('command', 'time set day')
    host.call('command', 'fill -8 99 -8 8 99 8 minecraft:stone')
    host.call('command', 'fill -8 100 -8 8 105 8 minecraft:air')
    host.call('command', 'tp TailingHost 0.5 100 0.5 0 0')
    host.call('command', 'tp TailingGuest 0.5 100 3.5 180 0')
    host.call('look-at', 0.5, 101.0, 3.5)
    time.sleep(2)
    if args.sync:
        guest.call('look-at', 0.5, 101.0, 0.5)
        # The host's own first-person arm is drawn with its launcher skin, so the
        # opt-out check compares against this stock-remote frame instead of zero.
        stock_remote = screenshot(host, 'stock-remote')
        assert stock_remote[0] < 50, stock_remote
        guest.write_sync(share=(255, 0, 235, 255))
        expect_image(host, 'received-guest', lambda counts: counts[0] > 500)
        expect_image(guest, 'received-launcher-skin', lambda counts: counts[1] > 500)
        host.write_sync(relay=True, local_override=(0, 255, 0, 255))
        expect_image(host, 'manual-override', lambda counts: counts[1] > 500 and counts[0] < 50)
        host.write_sync(relay=True)
        expect_image(host, 'restored-network-skin', lambda counts: counts[0] > 500)
        guest.write_sync(send=False)
        expect_image(host, 'sender-opted-out',
                     lambda counts: counts[0] < 50 and abs(counts[1] - stock_remote[1]) < 300)
        print('LAN synchronization screenshot checks passed', flush=True)
    else:
        base_pink, base_green = screenshot(host, 'stock')
        directory = host.dir / 'config/skin_tailing'
        skins = directory / 'skins'
        skins.mkdir(parents=True)
        Image.new('RGBA', (64, 64), (255, 0, 235, 255)).save(skins / 'guest.png')
        (directory / 'skins.toml').write_text('[name.TailingGuest]\nfile = "guest.png"\nmodel = "alex"\n')
        expect_image(host, 'assigned', lambda c: c[0] > base_pink + 200)
        Image.new('RGBA', (64, 32), (0, 255, 0, 255)).save(skins / 'replace.png')
        (skins / 'replace.png').replace(skins / 'guest.png')
        expect_image(host, 'replaced', lambda c: c[1] > base_green + 200 and c[0] < base_pink + 50)
        host.call('key', 'F1', 'tap')
        expect_image(host, 'hud-hidden', lambda c: c[1] > base_green + 200)
        (directory / 'skins.toml').write_text('')
        expect_image(host, 'removed', lambda c: c[0] < base_pink + 50 and c[1] < base_green + 50)
        print('LAN screenshot checks passed', flush=True)
finally:
    try:
        if guest:
            guest.close()
    finally:
        if host:
            host.close()

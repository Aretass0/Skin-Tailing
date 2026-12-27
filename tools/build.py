#!/usr/bin/env python3
"""Package Skin Tailing or stage and compile it with the pinned Horizon source."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / '.work'
NATIVE = json.loads((ROOT / 'horizon-native.json').read_text())
SOURCES = (
    'horizon-mixin.toml',
    'src/lib.rs',
    'src/lan.rs',
    'src/transport.rs',
    'src/horizon_280c0ed/adapter.rs',
    'src/horizon_280c0ed/apply.rs',
    'src/horizon_280c0ed/client_tick.rs',
    'src/horizon_280c0ed/server_tick.rs',
    'src/horizon_280c0ed/receive.rs',
    'src/horizon_280c0ed/relay.rs',
    'src/horizon_280c0ed/leave.rs',
    'src/horizon_280c0ed/disconnect.rs',
    'src/horizon_280c0ed/stop.rs',
    'LICENSE',
)


def check_manifest():
    mod = tomllib.loads((ROOT / 'horizon-mixin.toml').read_text())
    cargo = tomllib.loads((ROOT / 'Cargo.toml').read_text())
    if (
        mod['compatibility']['horizon_revision'] != NATIVE['horizon']
        or mod['mod']['id'] != NATIVE['id']
        or mod['mod']['version'] != NATIVE['version']
        or cargo['package']['version'] != NATIVE['version']
    ):
        raise SystemExit('Package manifests disagree on the version or Horizon pin')


def package():
    location = ROOT / 'dist' / f"skin-tailing-{NATIVE['version']}.hnmod"
    location.parent.mkdir(exist_ok=True)
    with zipfile.ZipFile(location, 'w') as bundle:
        files = {'horizon-native.json': ROOT / 'horizon-native.json'}
        files.update({f"mixins/{NATIVE['id']}/{name}": ROOT / name for name in SOURCES})
        for name, path in sorted(files.items()):
            entry = zipfile.ZipInfo(name)
            entry.create_system = 3
            entry.external_attr = 0o100644 << 16
            bundle.writestr(entry, path.read_bytes(), compress_type=zipfile.ZIP_DEFLATED)
    print(location)


def compile_game(args):
    WORK.mkdir(exist_ok=True)
    stage = WORK / 'staged'
    with tempfile.TemporaryDirectory(prefix='build-inputs-', dir=WORK) as scratch:
        scratch = Path(scratch)
        source = scratch / 'horizon'
        source.mkdir()
        mods = scratch / 'mixins' / NATIVE['id']
        for name in SOURCES:
            destination = mods / name
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / name, destination)

        # The launcher also stages an archive. The pinned tree's agent-doc symlink
        # is outside the build and horizon-mixins rejects symlinks in its inputs.
        command = ['git', '-C', str(args.horizon_source.resolve()), 'archive',
                   NATIVE['horizon'], '--', '.', ':!CLAUDE.md']
        with subprocess.Popen(command, stdout=subprocess.PIPE) as git:
            with tarfile.open(fileobj=git.stdout, mode='r|') as tree:
                tree.extractall(source, filter='data')
            if git.wait() != 0:
                raise SystemExit('Could not export the pinned Horizon source')
        (source / '.horizon-revision').write_text(NATIVE['horizon'] + '\n')
        subprocess.run([args.mixins, 'apply', '--workspace', source, '--mods', mods.parent,
                        '--out', stage], check=True)
    env = os.environ | {'CARGO_TARGET_DIR': str(WORK / 'horizon-target')}
    env.setdefault('CARGO_PROFILE_DEV_DEBUG', '0')
    env.setdefault('CARGO_INCREMENTAL', '0')
    command = ['cargo', args.action, '--locked', '-p', 'horizon-client', '--bin', 'horizon-client']
    if not args.desktop_features:
        command.append('--no-default-features')
    if args.jobs:
        command.extend(['--jobs', str(args.jobs)])
    subprocess.run(command, cwd=stage, env=env, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest='action', required=True)
    subparsers.add_parser('package', help='Write the source bundle to dist/')
    for action in ('check', 'build'):
        sub = subparsers.add_parser(action, help=f'Run cargo {action} on staged Horizon')
        sub.add_argument('horizon_source', type=Path)
        sub.add_argument('--mixins', default='horizon-mixins')
        sub.add_argument('--jobs', type=int)
        sub.add_argument('--desktop-features', action='store_true')
    args = parser.parse_args()
    check_manifest()
    if args.action == 'package':
        package()
    else:
        try:
            compile_game(args)
        except subprocess.CalledProcessError as error:
            raise SystemExit(error.returncode) from None


if __name__ == '__main__':
    main()

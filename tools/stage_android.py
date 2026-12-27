#!/usr/bin/env python3
"""Stage the Skin Tailing adapter in GoyDevv/Horizon-Android v1.0.1."""

import argparse
import hashlib
import io
from pathlib import Path
import re
import shutil
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
REVISION = 'f1a105d2745a866fe287a8159738c0a20421f772'
APK_SHA256 = '712f83a8f74651e66a813e8680289e2918b932de998d28e312ece961910fb3ed'
CLIENT = Path('crates/horizon-client/src')
PINNED = {
    'game.rs': 'ae8a0094ed779dbf8de9a57fbfb7141dd1a6d0f33c570447a4bcbe4178be4eb4',
    'game/native_hooks.rs': '63148aa5bce9948a3447edd354180e974205a0fa567dbea81bb99707123417de',
    'game/remote.rs': '76a1c43bed04d38f0454f01386667603551d74e83c7e6e74e9a901cc797310f7',
}
HOOKS = {
    'native_client_tick_post': 'super::skin_tailing_transport::client_tick(self);',
    'native_server_tick': ('if matches!(phase, horizon_client::mod_api::ServerTickPhase::ServerTickEnd { .. }) {\n'
                           '            super::skin_tailing_transport::server_tick(self);\n        }'),
    'native_net_from_server': 'super::skin_tailing_transport::from_server(channel, data);',
    'native_net_from_client': 'super::skin_tailing_transport::from_client(self, player, channel, data);',
    'native_player_logged_out': 'super::skin_tailing_transport::leave(player);',
    'native_client_disconnecting': 'super::skin_tailing_transport::disconnect();',
    'native_server_stopping': 'super::skin_tailing_transport::stop();',
}


def insert_at_head(text, function, code):
    pattern = rf'(?m)^    (?:pub\(super\) )?fn {function}\([^{{]*\{{'
    result, count = re.subn(pattern, lambda match: match[0] + '\n        ' + code, text)
    if count != 1:
        raise SystemExit(f'Unexpected signature for {function} in the pinned Android source')
    return result


def engine_tables(reference_apk, result):
    with reference_apk.open('rb') as file:
        if hashlib.file_digest(file, 'sha256').hexdigest() != APK_SHA256:
            raise SystemExit('Reference APK does not match the published arm64-v8a checksum')
    with zipfile.ZipFile(reference_apk) as apk:
        engine = apk.read('assets/engine-data.zip')
    output = result / '.local/horizon-client/26.3'
    with zipfile.ZipFile(io.BytesIO(engine)) as tables:
        for entry in tables.infolist():
            relative = Path(entry.filename)
            if relative.is_absolute() or '..' in relative.parts or relative.suffix not in ('.json', '.nbt'):
                raise SystemExit('Unexpected entry in the reference engine tables')
            target = output / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            with tables.open(entry) as source, target.open('wb') as destination:
                shutil.copyfileobj(source, destination)


def stage(source, reference_apk=None):
    for name, expected in PINNED.items():
        path = source / CLIENT / name
        if hashlib.sha256(path.read_bytes()).hexdigest() != expected:
            raise SystemExit(f'{name} does not match the v1.0.1 source at {REVISION}')

    work = ROOT / '.work'
    work.mkdir(exist_ok=True)
    result = Path(tempfile.mkdtemp(prefix='android-staged-', dir=work))
    shutil.copytree(source, result, dirs_exist_ok=True,
                    ignore=shutil.ignore_patterns('.git', '.local', 'target'))
    game = result / CLIENT / 'game.rs'
    text = insert_at_head(game.read_text(), 'entity_geometry', 'remote::skin_tailing_renderer::apply(self);')
    text = text.replace('mod remote;\n', 'mod remote;\nmod skin_tailing_core;\nmod skin_tailing_lan;\nmod skin_tailing_transport;\n', 1)
    handoff = 'horizon_client::skins::appearance::configure(std::path::Path::new("."))?;'
    if text.count(handoff) != 1:
        raise SystemExit('Could not locate the pinned appearance handoff')
    text = text.replace(handoff, handoff + '\n        remote::skin_tailing_renderer::reset_for_launch();', 1)
    game.write_text(text)
    hooks = result / CLIENT / 'game/native_hooks.rs'
    text = hooks.read_text()
    for function, code in HOOKS.items():
        text = insert_at_head(text, function, code)
    hooks.write_text(text)
    remote = result / CLIENT / 'game/remote.rs'
    with remote.open('a') as target:
        target.write('\npub(in crate::game) mod skin_tailing_renderer;\n')
    files = {
        'lib.rs': 'game/skin_tailing_core.rs',
        'lan.rs': 'game/skin_tailing_lan.rs',
        'transport.rs': 'game/skin_tailing_transport.rs',
        'horizon_280c0ed/adapter.rs': 'game/remote/skin_tailing_renderer.rs',
    }
    for origin, destination in files.items():
        path = result / CLIENT / destination
        path.parent.mkdir(exist_ok=True)
        shutil.copyfile(ROOT / 'src' / origin, path)
    notice = result / 'THIRD_PARTY_NOTICES.md'
    with notice.open('a') as target:
        target.write('\n## Skin Tailing\n\n' + (ROOT / 'LICENSE').read_text())
    if reference_apk:
        engine_tables(reference_apk, result)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path, help='Local source tree for the v1.0.1 tag')
    parser.add_argument('--reference-apk', type=Path, help='Use the pinned release APK for generated engine tables only')
    args = parser.parse_args()
    print(stage(args.source.resolve(), args.reference_apk))


if __name__ == '__main__':
    main()

"""Package the self-contained Windows x64 client built from this source tree."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib
import zipfile


ROOT = Path(__file__).resolve().parents[2]
PLATFORM = 'windows-x64'
RUST_PROGRAMS = {
    'frontend': {'it-organizer-native': 'IT-Organizer-Pro'},
    'migration': {
        'itop-legacy-import': 'itop-legacy-import',
        'itop-key-export': 'itop-key-export',
        'itop-team-crypto': 'itop-team-crypto',
    },
}
UI_TEST_MARKERS = (
    b'ITOP_UI_CLIPBOARD_TEST', b'ui-test-passphrase-only', b'ITOP_UI_TEAM_CONFIG',
    b'ITOP_UI_COMPARISON_CONFIG', b'ITOP_UI_LARGE_RPC_REPORT', b'ITOP_UI_SYSTEM_THEME_CONFIG',
)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('platform', choices=[PLATFORM])
    parser.add_argument('--output-root', type=Path, default=ROOT/'native/output')
    parser.add_argument('--publish-dir', type=Path, default=ROOT/'native/output/publish')
    parser.add_argument('--rust-root', type=Path, default=ROOT)
    parser.add_argument('--cargo-home', type=Path)
    parser.add_argument('--code-commit')
    parser.add_argument('--stable-candidate', action='store_true')
    args = parser.parse_args()
    args.output_root.mkdir(parents=True, exist_ok=True)
    package = args.output_root / PLATFORM
    archive = package.with_suffix('.zip')
    if package.exists() or archive.exists():
        parser.error('Choose a fresh output directory for this build.')

    rust_programs = {}
    for project, names in RUST_PROGRAMS.items():
        binaries = args.rust_root / 'native' / project / 'target/x86_64-pc-windows-msvc/release'
        for source, output in names.items():
            rust_programs[output + '.exe'] = binaries / (source + '.exe')
    frontend = rust_programs['IT-Organizer-Pro.exe'].read_bytes()
    if any(marker in frontend for marker in UI_TEST_MARKERS):
        parser.error('A UI-test frontend cannot be distributed.')
    subprocess.run([sys.executable, ROOT/'native/scripts/check-windows-runtime.py',
                    *rust_programs.values()], check=True)
    backend = args.publish_dir / 'Organizer.Backend.exe'
    inputs = {path.name for path in args.publish_dir.iterdir() if path.suffix.lower() != '.pdb'}
    if inputs != {backend.name} or not backend.is_file():
        parser.error('Expected a self-contained, single-file Windows backend.')

    version = tomllib.loads((ROOT/'native/frontend/Cargo.toml').read_text())['package']['version']
    commit = args.code_commit or subprocess.check_output(
        ['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip()
    with tempfile.TemporaryDirectory(dir=args.output_root) as tmp:
        stage = Path(tmp) / PLATFORM
        app = stage/'IT-Organizer-Pro'
        app.mkdir(parents=True)
        for name, program in rust_programs.items():
            shutil.copy2(program, app/name)
        shutil.copy2(backend, app/backend.name)
        shutil.copy2(ROOT/'README.md', stage/'LIESMICH.md')
        shutil.copy2(ROOT/'LICENSE', stage/'LICENSE')
        licenses = stage/'licenses'
        licenses.mkdir()
        for name in ['LICENSE', 'SourceCodePro-LICENSE.md', 'UnicodeFallback-OFL.txt', 'NotoEmoji-OFL.txt']:
            shutil.copy2(ROOT/'assets/fonts'/name, licenses/name)
        env = os.environ.copy()
        if args.cargo_home:
            env['CARGO_HOME'] = str(args.cargo_home)
        subprocess.run([sys.executable, ROOT/'native/scripts/collect-licenses.py',
                        licenses/'THIRD-PARTY-NOTICES.txt'], check=True, env=env)
        status = dict(version=version, platform=PLATFORM, manualPlatformTest=False,
                      publisherSignature='unsigned', architecture='C#/.NET 10 backend; Rust/egui frontend')
        scope = 'stable-release-candidate' if args.stable_candidate else 'development-preview'
        build = dict(codeCommit=commit, platform=PLATFORM, completionScope=scope,
                     completePlatformAcceptance=False)
        for name, data in [('build-status.json', status), ('BUILD-INFO.json', build)]:
            (stage/name).write_text(json.dumps(data, indent=2)+'\n', encoding='utf-8')
        zip_path = stage.with_suffix('.zip')
        with zipfile.ZipFile(zip_path, 'w', compression=zipfile.ZIP_DEFLATED) as output:
            for path in sorted(stage.rglob('*')):
                if path.is_file():
                    output.write(path, path.relative_to(stage.parent))
        stage.rename(package)
        zip_path.rename(archive)
    print(archive)


if __name__ == '__main__':
    main()

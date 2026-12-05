"""Collect upstream license files from the exact locally built dependency versions."""
import json, os, pathlib, sys, tomllib, xml.etree.ElementTree as ET
root=pathlib.Path(__file__).resolve().parents[2]
output=pathlib.Path(sys.argv[1]);output.parent.mkdir(parents=True,exist_ok=True)
registries=list(dict.fromkeys([pathlib.Path(os.environ.get('CARGO_HOME',pathlib.Path.home()/'.cargo'))/'registry/src',pathlib.Path.home()/'.cargo/registry/src']))
sections=['IT-Organizer Pro: third-party license notices\nVersions are recorded in the included source lockfiles.\n']
seen=set()
for lock in [root/'native/frontend/Cargo.lock',root/'native/migration/Cargo.lock']:
    for package in tomllib.loads(lock.read_text())['package']:
        key=(package['name'],package['version'])
        if key in seen or 'source' not in package:continue
        seen.add(key)
        directories=[directory for registry in registries for directory in registry.glob(f'*/{key[0]}-{key[1]}')]
        if not directories:continue # Another platform's dependency, not built on this runner.
        directory=directories[0];manifest=tomllib.loads((directory/'Cargo.toml').read_text())['package']
        sections.append(f'\n=== {key[0]} {key[1]} ===\nLicense: {manifest.get("license","see upstream license file")}\nSource: {manifest.get("repository","")}\n')
        files=[p for p in directory.iterdir() if p.is_file() and (p.name.lower().startswith(('license','licence','copying','copyright')))]
        license_file=manifest.get('license-file',manifest.get('license_file'))
        if license_file and (directory/license_file).is_file():files.append(directory/license_file)
        for file in sorted(set(files)):sections.append(file.name+'\n'+file.read_text(errors='replace'))
        if key[0]=='epaint_default_fonts':
            for file in (directory/'fonts').glob('*.txt'):
                if file.name!='egui-icons.txt':sections.append(file.name+'\n'+file.read_text(errors='replace'))
nuget=pathlib.Path(os.environ.get('NUGET_PACKAGES',pathlib.Path.home()/'.nuget/packages'))
lock=json.loads((root/'native/backend/packages.lock.json').read_text())
for group in lock['dependencies'].values():
    for name,meta in group.items():
        if meta.get('type')=='Project':continue # Repository-owned assemblies are not NuGet packages.
        directory=nuget/name.lower()/meta['resolved']
        sections.append(f'\n=== {name} {meta["resolved"]} ===\n')
        for spec in directory.glob('*.nuspec'):
            doc=ET.parse(spec)
            for tag in ['copyright','license']:
                node=doc.find(f'.//{{*}}{tag}')
                if node is not None:sections.append(tag+': '+(node.text or ''))
        for file in directory.iterdir():
            if file.is_file() and file.name.lower().startswith(('license','thirdparty')):sections.append(file.read_text(errors='replace'))
# NuGet license expressions refer to standard license texts.
sections.append('''MIT License\nPermission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:\nThe above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.\nTHE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.''')
dotnet=pathlib.Path(os.environ.get('DOTNET_ROOT',pathlib.Path.home()/'.local/share/it-organizer-dev/dotnet'))
for name in ['LICENSE.txt','ThirdPartyNotices.txt']:
    file=dotnet/name
    if file.is_file():sections.append('\n.NET '+name+'\n'+file.read_text(errors='replace'))
output.write_text('\n\n'.join(sections),encoding='utf-8')

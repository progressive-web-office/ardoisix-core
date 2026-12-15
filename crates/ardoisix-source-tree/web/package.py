#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Progressive Web Office contributors
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Package an already-built wasm, adapter, lockfile and dependency notices.

Run only against the pinned source and toolchain used for the build. No network
is contacted: cargo metadata is explicitly offline and locked. The output must
not already exist. This script does not build or publish anything.
"""
import hashlib
import json
import pathlib
import shutil
import subprocess
import sys

root = pathlib.Path(__file__).resolve().parents[3]
if len(sys.argv) != 4:
    raise SystemExit('usage: package.py WASM OUTPUT_DIR SOURCE_COMMIT')
wasm = pathlib.Path(sys.argv[1]).resolve(strict=True)
out = pathlib.Path(sys.argv[2]).resolve()
commit = sys.argv[3]
if len(commit) != 40 or any(c not in '0123456789abcdef' for c in commit):
    raise SystemExit('SOURCE_COMMIT must be a full lowercase Git SHA')
head = subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=root, text=True).strip()
status = subprocess.check_output(['git', 'status', '--porcelain', '--untracked-files=all'], cwd=root, text=True)
if head != commit or status:
    raise SystemExit('source checkout must be clean and at SOURCE_COMMIT')
metadata = json.loads(subprocess.check_output([
    'cargo', 'metadata', '--offline', '--locked', '--format-version', '1',
    '--filter-platform', 'wasm32-unknown-unknown',
], cwd=root))
packages = {p['id']: p for p in metadata['packages']}
nodes = {n['id']: n for n in metadata['resolve']['nodes']}
source = next(p['id'] for p in packages.values() if p['name'] == 'ardoisix-source-tree' and p['source'] is None)
pending, visited = [source], set()
while pending:
    ident = pending.pop()
    if ident in visited:
        continue
    visited.add(ident)
    pending.extend(dep['pkg'] for dep in nodes[ident]['deps'])

out.mkdir(parents=True, exist_ok=False)
shutil.copyfile(wasm, out / 'ardoisix_source_tree.wasm')
shutil.copyfile(root / 'Cargo.lock', out / 'Cargo.lock')
shutil.copyfile(root / 'LICENSE.md', out / 'LICENSE.md')
shutil.copyfile(root / 'crates/ardoisix-source-tree/web/source-tree.mjs', out / 'source-tree.mjs')
shutil.copyfile(root / 'crates/ardoisix-source-tree/THIRD_PARTY.md', out / 'THIRD_PARTY.md')
third_party = []
for ident in sorted(visited):
    package = packages[ident]
    if not package['source']:
        continue
    source_dir = pathlib.Path(package['manifest_path']).parent
    notices = [p for p in source_dir.iterdir() if p.is_file() and
               (p.name.upper().startswith(('LICENSE', 'COPYING', 'NOTICE', 'COPYRIGHT')))]
    if not notices:
        raise SystemExit(f"missing license text for {package['name']} {package['version']}")
    target = out / 'licenses' / f"{package['name']}-{package['version']}"
    target.mkdir(parents=True)
    for notice in notices:
        shutil.copyfile(notice, target / notice.name)
    third_party.append({'name': package['name'], 'version': package['version'], 'license': package['license']})
provenance = {
    'sourceCommit': commit,
    'rustc': subprocess.check_output(['rustc', '-Vv'], text=True).strip(),
    'cargo': subprocess.check_output(['cargo', '-V'], text=True).strip(),
    'target': 'wasm32-unknown-unknown',
    'build': 'SOURCE_DATE_EPOCH=0 RUSTFLAGS=--remap-path-prefix=<source>=/source cargo build --offline --locked --release --target wasm32-unknown-unknown -p ardoisix-source-tree',
    'dependencies': sorted(third_party, key=lambda p: p['name']),
}
(out / 'PROVENANCE.json').write_text(json.dumps(provenance, indent=2, ensure_ascii=False) + '\n')
paths = sorted(p for p in out.rglob('*') if p.is_file())
(out / 'SHA256SUMS').write_text(''.join(f'{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.relative_to(out).as_posix()}\n' for p in paths))

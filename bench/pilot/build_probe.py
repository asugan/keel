"""Offline B01 reference experiment. Never consumes a campaign or an agent target."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
TASK = ROOT / 'bench/tasks/6a-b01-keel'
PILOT = ROOT / 'bench/pilot'
WEB = ['--target', 'wasm32-unknown-unknown', '--profile', 'wasm-release']
SEED = [['check'], ['build'], ['build', *WEB]]


def output(*cmd, cwd=ROOT):
    return subprocess.check_output(cmd, cwd=cwd, text=True).strip()


def key(game):
    engine = game.with_name('game-keel')
    # The engine path varies, not the dependency contents. Include default feature
    # selections and both profile definitions via the complete manifests.
    h = hashlib.sha256(json.dumps([SEED, output('rustc', '-vV', cwd=game),
        output('cargo', '-Vv', cwd=game), sorted((k, v) for k, v in os.environ.items()
        if k.startswith(('CARGO_', 'RUST', 'CC', 'CFLAGS', 'AR')))]).encode())
    for file in [game/'Cargo.toml', game/'Cargo.lock', game/'rust-toolchain.toml',
                 *sorted(p for p in engine.rglob('*') if p.is_file())]:
        data = file.read_bytes()
        if file == game/'Cargo.toml':
            data = data.replace(bytes(engine), b'<engine>')
        h.update(str(file.relative_to(game.parent)).encode() + b'\0' + hashlib.sha256(data).digest())
    return h.hexdigest()


def prepare(folder):
    folder.mkdir()
    game = folder/'game'
    engine = folder/'game-keel'
    (engine/'docs').mkdir(parents=True)
    shutil.copy2(ROOT/'docs/api.md', engine/'docs')
    for name in ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml']:
        shutil.copy2(ROOT/name, engine/name)
    shutil.copytree(ROOT/'crates', engine/'crates', ignore=shutil.ignore_patterns('target', '.git'))
    output('keel', 'new', game, '--keel', engine, '--no-git')
    # Resolve the generated project's smaller lock before fingerprinting.
    output('cargo', 'tree', '--offline', '--depth', '0', cwd=game)
    return game


def mib(path):
    return int(output('du', '-sm', path).split()[0])


def seed_target(root):
    start = time.monotonic()
    game = prepare(root/'builder')
    digest = key(game)
    manifest = game/'Cargo.toml'
    original = manifest.read_bytes()
    manifest.write_bytes(original.replace(b'keel-app = {', b'keel-app = { default-features = false,'))
    if key(game) == digest:
        raise RuntimeError('feature change did not invalidate seed')
    manifest.write_bytes(original)
    # Select the dependency, never the game. No game binary, tests or incremental state.
    for args in SEED:
        subprocess.run(['cargo', *args, '--locked', '-p', 'keel-app'], cwd=game, check=True)
    target = root/digest
    (game/'target').rename(target)
    metrics = dict(seed=digest, seconds=time.monotonic()-start, mib=mib(target))
    (root/'seed.json').write_text(json.dumps(metrics, indent=2) + '\n')
    print(json.dumps(metrics), flush=True)
    return target


def trial(root, name, seed, previous):
    start = time.monotonic()
    game = prepare(root/name)
    row = dict(name=name, key=key(game))
    copy = time.monotonic()
    if seed:
        if row['key'] != seed.name:
            raise RuntimeError('seed mismatch')
        shutil.copytree(seed, game/'target')
    row['copy'] = time.monotonic()-copy
    # Mask all siblings, including the trusted seed. Only this trial is writable.
    box = ['bwrap', '--ro-bind', '/', '/', '--tmpfs', root, '--bind', game.parent, game.parent,
           '--ro-bind', root/'tools', root/'tools', '--dev-bind', '/dev', '/dev',
           '--tmpfs', '/tmp', '--chdir', game, '--']
    log = (game.parent/'commands.log').open('w')

    def run(*cmd):
        before = time.monotonic()
        result = subprocess.run([*box, *cmd], stdout=log, stderr=subprocess.STDOUT)
        if result.returncode:
            raise RuntimeError(f'{cmd}: {result.returncode}, see {log.name}')
        return time.monotonic()-before

    if previous:
        run('test', '!', '-e', previous)
        run('test', '!', '-e', 'target/sentinel')
    run('git', 'init', '-q')
    run('git', 'add', '.')
    run('git', 'update-ref', 'refs/bench/start', output('git', 'write-tree', cwd=game))
    row['native'] = run('cargo', 'build', '--locked')
    row['warmup'] = row['native'] + run('keel', 'verify')
    run('git', 'apply', TASK/'reference.patch')
    row['visible'] = run('keel', 'verify')
    shutil.copytree(TASK/'accept', game/'accept')
    shutil.copy2(TASK/'accept.verify', game/'accept.verify')
    row['accept'] = run('keel', 'verify', '--file', 'accept.verify')
    # Like the pilot, run the trusted post-session capture outside the workspace
    # sandbox. Chrome needs its own sandbox; do not disable it inside bwrap.
    visual = time.monotonic()
    subprocess.run([sys.executable, PILOT/'browser.py', 'keel', 'b01'], cwd=game,
                   stdout=log, stderr=subprocess.STDOUT, check=True)
    row['visual'] = time.monotonic()-visual
    row['total'] = time.monotonic()-start
    row['mib'] = mib(game/'target')
    for line in (game.parent/'times').read_text().splitlines():
        phase, seconds = line.split()
        row[phase] = row.get(phase, 0) + float(seconds)
    row['web_post'] = row['web_build'] - row['wasm']
    # Out-of-band negative controls; reset tracked files and the reference's new scenario.
    run('git', 'apply', '-R', TASK/'reference.patch')
    failures = {'start': ['patrol', 'hit', 'again', 'near'],
                'wrong-coin-edited': ['coin', 'hit'], 'wrong-no-reset': ['hit', 'again'],
                'wrong-once': ['again'], 'wrong-stationary': ['patrol', 'hit', 'again']}
    for patch in [None, *sorted(TASK.glob('wrong-*.patch'))]:
        if patch:
            run('git', 'apply', patch)
        result = subprocess.run([*box, 'keel', 'verify', '--file', 'accept.verify'],
                                stdout=subprocess.PIPE, stderr=log, text=True)
        log.write(result.stdout)
        log.flush()
        report = json.loads(result.stdout)
        case = patch.stem if patch else 'start'
        code, diagnostic = (1, 'E402') if patch else (3, 'E303')
        if (result.returncode != code or report['error_code'] != diagnostic or
                [f['check'] for f in report['failed']] != failures.pop(case)):
            raise RuntimeError(f'unexpected {case} result: {report}')
        if patch:
            run('git', 'apply', '-R', patch)
    if failures:
        raise RuntimeError(f'missing controls: {failures}')
    log.close()
    (game/'target/sentinel').write_text(name)
    (game.parent/'metrics.json').write_text(json.dumps(row, indent=2) + '\n')
    print(json.dumps(row), flush=True)
    return row


def main(root):
    os.environ.update(CARGO_INCREMENTAL='0', CARGO_NET_OFFLINE='true', CARGO_BUILD_JOBS='1',
                      RUST_TEST_THREADS='1', LP_NUM_THREADS='1', WGPU_BACKEND='vulkan',
                      VK_ICD_FILENAMES='/usr/share/vulkan/icd.d/lvp_icd.json')
    for var in ['DISPLAY', 'WAYLAND_DISPLAY', 'CARGO', 'CARGO_TARGET_DIR', 'CARGO_BUILD_BUILD_DIR']:
        os.environ.pop(var, None)
    os.environ['PATH'] = str(ROOT/'target/debug') + ':' + os.environ['PATH']
    root.mkdir()
    tools = root/'tools'
    tools.mkdir()
    for tool in ['cargo', 'keel']:
        path = tools/tool
        path.write_text(f'''#!/bin/bash
phase=
case "{tool} $1 $2" in
  'cargo build --target') phase=wasm ;;
  'cargo clippy '*|'cargo test '*|'cargo run '*) phase=native_mixed ;;
  'keel web run') phase=browser ;;
  'keel web build') phase=web_build ;;
esac
if [[ -n $phase ]]; then
  exec /usr/bin/time -a -o "$PWD/../times" -f "$phase %e" {shutil.which(tool)} "$@"
fi
exec {shutil.which(tool)} "$@"
''')
        path.chmod(0o755)
    os.environ['PATH'] = str(tools) + ':' + os.environ['PATH']
    seed = previous = None
    rows = []
    for i, mode in enumerate(['cold', 'warm', 'warm', 'cold', 'cold', 'warm']):
        if mode == 'warm' and not seed:
            seed = seed_target(root)
        name = f'{i//2+1}-{mode}'
        rows.append(trial(root, name, seed if mode == 'warm' else None, previous))
        previous = root/name/'game/target/sentinel'
        if i % 2:
            for shot in ['chrome-two.png', 'chrome-three.png']:
                output('keel', 'image', 'compare', *(root/r['name']/'game/target/accept'/shot for r in rows[-2:]))
    if any(r['key'] != seed.name for r in rows):
        raise RuntimeError('dependency inputs changed during experiment')
    (root/'results.json').write_text(json.dumps(rows, indent=2) + '\n')
    for mode in ['cold', 'warm']:
        for field in rows[0].keys() - {'name', 'key'}:
            values = [r[field] for r in rows if r['name'].endswith(mode)]
            print(mode, field, statistics.median(values), min(values), max(values))


if __name__ == '__main__':
    main(Path(sys.argv[1]).resolve())

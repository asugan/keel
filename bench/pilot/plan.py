"""Build the 6A preflight inventory. Does not launch agents or authorize scoring."""
import hashlib
import json
from pathlib import Path
import platform
import subprocess

ROOT = Path(__file__).resolve().parents[2]
TASKS = ROOT / 'bench/tasks'
ENGINES = ('keel', 'phaser')
TASK_IDS = ('b01', 'b02', 'b06')


def run(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def inventory():
    files = run('git', 'ls-files', '-z', '--cached', '--others', '--exclude-standard', '--',
                'bench/tasks/6a-*', 'bench/starters/phaser', 'crates', 'Cargo.lock',
                'Cargo.toml', 'rust-toolchain.toml', 'docs/api.md', 'docs/diagnostics.md')
    return {name: digest(ROOT / name) for name in sorted(files.split('\0')) if name}


def paired_tasks():
    prompts = {}
    for task in TASK_IDS:
        a, b = [TASKS / f'6a-{task}-{engine}' for engine in ENGINES]
        prompts[task] = (a / 'prompt.md').read_text().strip()
        common = ['prompt.md'] + (['setup.patch'] if task == 'b02' else [])
        for folder in (a, b):
            if not (folder / 'reference.patch').is_file() or not list(folder.glob('wrong-*.patch')):
                raise ValueError(f'{folder}: missing calibration cases')
            common.extend(p.relative_to(folder) for p in (folder / 'accept').glob('*.scenario')
                          if p.name != 'coin.scenario')
        for path in set(common):
            if digest(a / path) != digest(b / path):
                raise ValueError(f'{task}: different {path}')
    return prompts


def plan():
    order = [f'6a-{task}-{engine}' for r in range(3) for task in TASK_IDS
             for engine in (ENGINES if r % 2 == 0 else ENGINES[::-1])]
    return {
        'schema': 'keel-pilot-6a-preflight-1', 'scoring_authorized': False,
        'base': run('git', 'rev-parse', 'HEAD'), 'sha256': inventory(),
        'prompts': paired_tasks(), 'tools': ['bash', 'edit', 'read', 'write'],
        'host': platform.platform(), 'cpu': next(line.split(':', 1)[1].strip() for line in
                Path('/proc/cpuinfo').read_text().splitlines() if line.startswith('model name')),
        'versions': {exe: run(exe, '--version') for exe in
                     ['pi', 'google-chrome', 'rustc', 'cargo', 'node', 'npm', 'wasm-bindgen']},
        'packages': json.loads((ROOT / 'bench/starters/phaser/project/package.json').read_text()),
        'timeout_s': 1800, 'hard_token_ceiling': None,
        'slots': [{'slot': n, 'task': task, 'outcome': 'not_started', 'tokens': None,
                   'wall_ms': None} for n, task in enumerate(order, 1)],
    }


if __name__ == '__main__':
    print(json.dumps(plan(), indent=2))

"""Serial 6A-v3 campaign. Never resume/retry a slot or replace an existing run."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

from audit import MODEL, THINKING, reconcile_session
from plan import ROOT, digest, inventory, plan, run
from report import report as reconcile

HERE = Path(__file__).resolve().parent
PILOT = ROOT / 'target/pilot'
BINARY = ROOT/'target/debug/keel'
VALID = {'accepted', 'rejected', 'timed_out', 'token_limit'}
STOP = 1_000_000
ENV = {'VK_ICD_FILENAMES': '/usr/share/vulkan/icd.d/lvp_icd.json', 'WGPU_BACKEND': 'vulkan'}
LIMITS = ['MemoryMax=5G', 'MemoryHigh=3G', 'MemorySwapMax=256M', 'CPUQuota=150%', 'OOMPolicy=kill']


def save(path, value):
    with path.open('x') as f:
        json.dump(value, f, indent=2)
        f.write('\n')


def fingerprint(binary):
    return dict(sha256=inventory(), runner=digest(binary),
                pi_models_sha256=digest(Path.home()/'.pi/agent/models.json'),
                scripts={p.name:digest(p) for p in HERE.iterdir() if p.suffix in ('.py','.sh')},
                instructions=(Path.home()/'.pi/agent/AGENTS.md').read_text())


def validate_cases(name, report):
    expected = {'start', 'reference'} | {p.stem for p in (ROOT/'bench/tasks'/name).glob('wrong-*.patch')}
    cases = report['cases']
    if (report['task'] != name or report['error'] or len(cases) != len(expected)
            or {c['case'] for c in cases} != expected
            or any(c['accepted'] is not (c['case'] == 'reference') for c in cases)):
        raise ValueError(f'Calibration failed: {name}')


def calibrate(folder):
    folder.mkdir(parents=True)
    frozen = fingerprint(BINARY)
    artifacts = {}
    for name in sorted({s['task'] for s in plan()['slots']}):
        args = [BINARY, 'bench', 'check', ROOT/'bench/tasks'/name, '--out', folder/name]
        for k, v in ENV.items():
            args.extend(['--env', f'{k}={v}'])
        path = folder/f'{name}.json'
        with path.open('x') as log:
            subprocess.run(args, stdout=log, check=True)
        validate_cases(name, json.loads(path.read_text()))
        artifacts[path.name] = digest(path)
    cmd = ['systemd-run','--user','--scope','--quiet']
    for limit in LIMITS:
        cmd.extend(['-p', limit])
    path = folder/'visual-ref.log'
    with path.open('x') as log:
        subprocess.run([*cmd, 'bash', HERE/'reference.sh'], stdout=log, stderr=subprocess.STDOUT, check=True)
    if 'Visual checks passed:' not in path.read_text() or frozen != fingerprint(BINARY):
        raise ValueError('Incomplete or stale calibration')
    artifacts[path.name] = digest(path)
    save(folder/'calibration.json', dict(frozen, artifacts=artifacts))


def freeze(out, folder):
    data = plan()
    calibration = json.loads((folder/'calibration.json').read_text())
    artifacts = calibration.pop('artifacts')
    if calibration != fingerprint(BINARY):
        raise ValueError('Recalibrate after runner, fixture or script changes')
    data.update(calibration, artifacts=artifacts)
    expected = {s['task']+'.json' for s in data['slots']} | {'visual-ref.log'}
    if set(artifacts) != expected:
        raise ValueError('Incomplete calibration inventory')
    for filename in expected:
        if digest(folder/filename) != artifacts[filename]:
            raise ValueError(f'Changed calibration: {filename}')
        if filename.endswith('.json'):
            validate_cases(Path(filename).stem, json.loads((folder/filename).read_text()))
    out.mkdir()
    for filename in expected:
        shutil.copy(folder/filename, out/filename)
    binary = out/'keel'
    shutil.copy(BINARY, binary)
    data.update(schema='keel-pilot-6a-v3', scoring_authorized=True,
                model=MODEL, thinking=THINKING, soft_stop_tokens=STOP,
                token_policy='Poll Pi usage every 2s and on exit. Overshoot possible. No hard cap.',
                systemd=LIMITS, cargo_jobs=1, rust_test_threads=1, lp_threads=1,
                display=None, viewport=[960,540], dpr=1, chrome='ANGLE SwiftShader', env=ENV,
                compiler_cache='New game and target per attempt; shared Cargo/npm download caches. Warm native or npm verify before timing. Hidden Chrome outside timer.',
                docs='Game AGENTS.md, bundled docs and types; no web tools. Review any dependency source lookups.',
                ram=Path('/proc/meminfo').read_text().splitlines()[0], kernel=run('uname','-r'),
                wasm_opt=run('wasm-opt','--version'), started=time.time())
    save(out/'manifest.json',data)
    return data


def attempt(out, work, slot, trees=None):
    if trees is None:
        trees = {}
    name = slot['task']
    _, task, engine = name.split('-')
    dst = out / f"{slot['slot']:02}-{name}"
    dst.mkdir()
    args = [out/'keel','bench','run', ROOT/'bench/tasks'/name, '--work',work, '--out',dst,
            '--agent', HERE/'agent.py','--model',MODEL,'--thinking',THINKING,
            '--max-tokens',str(STOP),'--timeout','1800']
    for key,v in ENV.items():
        args.extend(['--env',f'{key}={v}'])
    save(dst/'start.json', dict(slot,started=time.time()))
    with (dst/'stdout.json').open('x') as stdout, (dst/'stderr.log').open('x') as stderr:
        rc = subprocess.run(args, stdout=stdout, stderr=stderr).returncode
    result = dict(slot, outcome='runner_failed', exit=rc)
    if (dst/'trace.json').exists():
        trace = json.loads((dst/'trace.json').read_text())
        result.update(outcome=trace['outcome'], wall_ms=trace['wall_ms'], tokens=(trace.get('tokens') or {}).get('total'))
        tree = trace.get('start_tree')
        if (not tree or trees.setdefault(name, tree) != tree or trace.get('task') != name
                or trace.get('model') != MODEL or trace.get('thinking') != THINKING
                or sorted(trace.get('context', {}).get('tools', [])) != ['bash','edit','read','write']
                or not trace['before']['passed']):
            result['outcome'] = 'invalid_setup'
        if result['outcome'] in VALID:
            try:
                result.update(reconcile_session(dst, trace))
            except (ValueError, TypeError, KeyError, IndexError, OSError) as error:
                result.update(outcome='invalid_measurement', reason=str(error), tokens=None)
        if result['outcome'] == 'accepted' and (engine,task) != ('phaser','b02'):
            cmd = ['systemd-run','--user','--scope','--quiet']
            for limit in LIMITS:
                cmd.extend(['-p',limit])
            cmd.extend(['timeout','900','python3',HERE/'browser.py',engine,task])
            env = dict(os.environ, **ENV, PATH=str(out)+':'+os.environ['PATH'],CARGO_BUILD_JOBS='1')
            env.pop('DISPLAY',None)
            env.pop('WAYLAND_DISPLAY',None)
            start = time.monotonic()
            with (dst/'chrome.log').open('x') as log:
                status = subprocess.run(cmd, cwd=work, env=env, stdout=log, stderr=subprocess.STDOUT).returncode
            result['chrome_s'] = time.monotonic()-start
            if (work/'target/accept').is_dir():
                shutil.copytree(work/'target/accept',dst/'chrome')
            result['chrome_exit'] = status
            if status:
                result['outcome'] = 'rejected' if status == 65 else 'chrome_failed'
    if result['outcome'] not in VALID:
        result['tokens'] = None
    result['evidence'] = {str(p.relative_to(dst)):digest(p) for p in dst.rglob('*') if p.is_file()}
    save(dst/'result.json',result)
    print(json.dumps({k:v for k,v in result.items() if k != 'evidence'}),flush=True)
    return result


if __name__ == '__main__':
    os.chdir(ROOT)
    if sys.argv[1:] == ['--calibrate']:
        calibrate(PILOT/'calibration-v3')
        raise SystemExit(0)
    if sys.argv[1:] != ['--run-v3', '--accept-soft-stop']:
        raise SystemExit('Use --calibrate first. --run-v3 --accept-soft-stop starts 18 real sessions.')
    out = PILOT/'scored-v3'
    manifest = freeze(out, PILOT/'calibration-v3')
    scratch = Path(tempfile.mkdtemp(prefix='pilot6a-'))
    trees = {}
    for slot in manifest['slots']:
        if (json.loads((out/'manifest.json').read_text()) != manifest
                or any(manifest[k] != v for k,v in fingerprint(out/'keel').items())):
            raise SystemExit('Frozen sources changed. No further sessions launched.')
        work = scratch/'game'
        result = attempt(out,work,slot,trees)
        # Keep previous outputs inaccessible and preserve a constant game path.
        if work.exists():
            work.rename(scratch/str(slot['slot']))
        save(out/f"report-{slot['slot']:02}.json", reconcile(out))
        if result['outcome'] not in VALID:
            raise SystemExit('Paused for review. No retries.')

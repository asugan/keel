"""Serial 6A-v2 campaign. Never resume/retry a slot or replace an existing run."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

from plan import ROOT, digest, inventory, plan, run
from report import report as reconcile

HERE = Path(__file__).resolve().parent
PILOT = ROOT / 'target/pilot'
MODEL = 'cliproxy-openai/gpt-6-luna'
THINKING = 'xhigh'
STOP = 1_000_000
ENV = {'VK_ICD_FILENAMES': '/usr/share/vulkan/icd.d/lvp_icd.json', 'WGPU_BACKEND': 'vulkan'}
LIMITS = ['MemoryMax=5G', 'MemoryHigh=3G', 'MemorySwapMax=256M', 'CPUQuota=150%', 'OOMPolicy=kill']


def save(path, value):
    with path.open('x') as f:
        json.dump(value, f, indent=2)
        f.write('\n')


def freeze(out):
    data = plan()
    paths = [PILOT / f'v2-{task}.json' for task in ('b01', 'b02', 'b06')]
    paths += [PILOT / f'cal-{task}.json' for task in ('b01', 'b02', 'b06')]
    for path in paths:
        report = json.loads(path.read_text())
        if report['error'] or not all(c['accepted'] == (c['case'] == 'reference') for c in report['cases']):
            raise ValueError(f'Calibration failed: {path}')
        shutil.copy(path, out / (report['task'] + '.json'))
    if 'Visual checks passed:' not in (PILOT/'visual-ref.log').read_text():
        raise ValueError('Chrome reference checks incomplete')
    shutil.copy(PILOT/'visual-ref.log', out/'visual-ref.log')
    binary = out/'keel'
    shutil.copy(ROOT/'target/debug/keel', binary)
    data.update(schema='keel-pilot-6a-v2', scoring_authorized=True,
                model=MODEL, thinking=THINKING, soft_stop_tokens=STOP,
                token_policy='Poll Pi usage every 2s and on exit. Overshoot possible. No hard cap.',
                systemd=LIMITS, cargo_jobs=1, rust_test_threads=1, lp_threads=1,
                display=None, viewport=[960,540], dpr=1, chrome='ANGLE SwiftShader', env=ENV,
                compiler_cache='New game and target per attempt; shared Cargo/npm download caches. Warm native or npm verify before timing. Hidden Chrome outside timer.',
                instructions=(Path.home()/'.pi/agent/AGENTS.md').read_text(),
                docs='Game AGENTS.md, bundled docs and types; no web tools. Review any dependency source lookups.',
                runner=digest(binary), scripts={p.name:digest(p) for p in HERE.iterdir() if p.is_file()},
                ram=Path('/proc/meminfo').read_text().splitlines()[0], kernel=run('uname','-r'),
                wasm_opt=run('wasm-opt','--version'), started=time.time())
    save(out/'manifest.json',data)
    return data


def attempt(out, work, slot):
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
        if (trace.get('model') != MODEL or trace.get('thinking') != THINKING
                or sorted(trace.get('context', {}).get('tools', [])) != ['bash','edit','read','write']
                or not trace['before']['passed']):
            result['outcome'] = 'invalid_setup'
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
            if status:
                result['outcome'] = 'chrome_failed'
    save(dst/'result.json',result)
    print(json.dumps(result),flush=True)
    return result


if __name__ == '__main__':
    if sys.argv[1:] != ['--run']:
        raise SystemExit('Use plan.py for preflight; --run starts 18 real agent sessions.')
    os.chdir(ROOT)
    out = PILOT/'scored-v2'
    out.mkdir()
    manifest = freeze(out)
    scratch = Path(tempfile.mkdtemp(prefix='pilot6a-'))
    for slot in manifest['slots']:
        if inventory() != manifest['sha256'] or any(digest(HERE/k) != h for k,h in manifest['scripts'].items()):
            raise SystemExit('Frozen sources changed. No further sessions launched.')
        work = scratch/'game'
        result = attempt(out,work,slot)
        # Keep previous outputs inaccessible and preserve a constant game path.
        if work.exists():
            work.rename(scratch/str(slot['slot']))
        save(out/f"report-{slot['slot']:02}.json", reconcile(out))
        if result['outcome'] in ('invalid_setup','runner_failed','no_session','agent_failed','chrome_failed','bad_session'):
            raise SystemExit('Paused for review. No retries.')

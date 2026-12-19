"""Hidden Chrome checks. Run from a prepared workspace, after the agent exits."""
import json
import os
from pathlib import Path
import subprocess
import sys
from PIL import Image

engine, task = sys.argv[1:]
os.environ['KEEL_CHROME'] = str(Path(__file__).resolve().with_name('chrome.sh'))
out = Path('target/accept')
out.mkdir(parents=True, exist_ok=True)


def run(*args):
    subprocess.run(args, check=True)


def reject(message):
    # Reserve 65 for a measured pixel mismatch, not a browser or runner error.
    print(message, file=sys.stderr)
    raise SystemExit(65)


def keel_build(samples):
    # Only the disposable engine copy is instrumented. Feed the recorded actions
    # to Session before drawing, replacing real time with an exact tick count.
    # The requested frame count selects the sample; subsequent draws are frozen.
    runner = Path(str(Path.cwd()) + '-keel/crates/keel-app/src/runner.rs')
    original = runner.read_text()
    cases = []
    for index, name in enumerate(samples, 1):
        at = 0
        steps = []
        for line in Path(f'accept/{name}.scenario').read_text().splitlines():
            words = line.split('#')[0].split()
            if not words:
                continue
            if words[0] == 'ticks':
                end = int(words[1])
            elif words[0].isdigit():
                steps.append(f'self.session.run({int(words[0]) - at});')
                at = int(words[0])
                for edge in words[1:]:
                    op = {'+': 'press', '-': 'release'}[edge[0]]
                    steps.append(f'self.session.{op}("{edge[1:]}").unwrap();')
        steps.append(f'self.session.run({end-at});')
        cases.append(f'Some({index}) => {{ {" ".join(steps)} }}')
    start = original.index('        for _ in 0..state.clock.advance(dt)')
    stop = original.index('        let frame = Frame {', start)
    adapter = 'if self.session.tick() == 0 { match self.config.frames { ' + ','.join(cases) + ', _ => unreachable!() } }\n'
    try:
        runner.write_text((original[:start] + adapter + original[stop:]).replace('alpha: state.clock.alpha(),', 'alpha: 1.0,'))
        run('keel', 'web', 'build', '--bin', 'game')
    finally:
        runner.write_text(original)


def capture(samples):
    if engine == 'keel':
        keel_build(samples)
    for i, name in enumerate(samples, 1):
        shot = out / f'chrome-{name}.png'
        if engine == 'keel':
            run('keel', 'web', 'run', '--skip-build', '--bin', 'game', '--backend', 'webgl2', '--size', '960x540', '--frames', str(i), '--screenshot', shot)
        else:
            run('node', 'accept/scenario.mjs', f'accept/{name}.scenario', '--screenshot', shot)
        yield shot


if task == 'b02':
    regions = {'idle': 210, 'run-early': 252, 'run-late': 378, 'run-wrapped': 438,
               'left': 42, 'stopped-left': 168, 'restart': 360}
    for key, shot in zip(regions, capture(['img-' + key for key in regions])):
        comparison = subprocess.run(['keel', 'image', 'compare', shot, f'accept/{key}.png',
                                     '--region', f'{regions[key]},240,60,60', '--tolerance', '1'])
        if comparison.returncode == 1:
            reject(f'{shot}: unexpected sprite')
        comparison.check_returncode()
elif task == 'b01':
    # Identical player, enemy, score and coin after 60 steps; only lives differ.
    Path('accept/three.scenario').write_text('keel-scenario 1\nseed 1\nticks 60\n')
    Path('accept/two.scenario').write_text('keel-scenario 1\nseed 1\nticks 60\n0 +right\n40 -right\n')
    a, b = capture(['three', 'two'])
    for shot, y in [(a, 90), (b, 90)]:
        crop = Image.open(shot).convert('RGB').crop((465, y*3-12, 495, y*3+12))
        red = sum(r > 150 and r > g*1.4 and r > b*1.4 for r,g,b in crop.getdata())
        if red < 648:
            reject(f'{shot}: enemy missing ({red}/720 red pixels)')
    difference = subprocess.run(['keel','image','compare',a,b,'--region','0,0,960,540','--tolerance','1'],capture_output=True,text=True)
    if difference.returncode not in (0, 1):
        difference.check_returncode()
    if difference.returncode == 0 or json.loads(difference.stdout)['differing'] < 3:
        reject('no visible lives change at tick 60')
else:
    # At edge contact the yellow coin must still be in its original position.
    for shot in capture(['reported', 'below']):
        crop = Image.open(shot).convert('RGB').crop((711,261,729,279))
        if sum(max(abs(x-y) for x,y in zip(pixel,(242,201,76))) <= 1 for pixel in crop.getdata()) < 300:
            reject(f'{shot}: coin moved on edge contact')

"""6A-v2 operational amendment: keep E509 in slot 5, run only 6–18."""
import json
import os
from pathlib import Path
import time

from campaign import HERE, MODEL, PILOT, ROOT, THINKING, attempt, digest, inventory, reconcile, save


def main():
    os.chdir(ROOT)
    out = PILOT/'scored-v2'
    manifest = json.loads((out/'manifest.json').read_text())
    prior = reconcile(out)['rows']
    if ([r['outcome'] for r in prior] != ['accepted']*4 + ['agent_failed'] + ['not_started']*13
            or len(list(out.glob('*/start.json'))) != 5):
        raise SystemExit('Not at the recorded pause. No retries.')
    if (MODEL, THINKING, digest(out/'keel')) != (manifest['model'],manifest['thinking'],manifest['runner']):
        raise SystemExit('Runner or model changed')
    scripts = dict(manifest['scripts'])
    if digest(out/'agent-original.py') != scripts['agent.py']:
        raise SystemExit('Missing original launcher')
    scripts['agent.py'] = digest(HERE/'agent.py')
    scripts[Path(__file__).name] = digest(Path(__file__))
    save(out/'amendment-06.json',dict(time=time.time(), first_slot=6, scripts=scripts,
         reason='Slot 5 E509: Pi could not persist its OAuth refresh. Permit write on existing auth file only. No changes to model, game, checks, prompts or budget. No retry.'))
    scratch = Path(json.loads((out/'05-6a-b06-keel/trace.json').read_text())['work']).parent
    for slot in manifest['slots'][5:]:
        if inventory() != manifest['sha256'] or any(digest(HERE/k)!=h for k,h in scripts.items()):
            raise SystemExit('Frozen sources changed')
        work = scratch/'game'
        result = attempt(out,work,slot)
        if work.exists():
            work.rename(scratch/str(slot['slot']))
        save(out/f"report-{slot['slot']:02}.json",reconcile(out))
        if result['outcome'] in ('invalid_setup','runner_failed','no_session','agent_failed','chrome_failed','bad_session'):
            raise SystemExit('Paused for review. No retries.')


if __name__=='__main__':
    main()

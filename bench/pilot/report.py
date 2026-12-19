"""Reconcile every scheduled slot, including interruptions. No cross-study pooling."""
import json
from pathlib import Path
from statistics import median
import sys


def read(path):
    return json.loads(path.read_text()) if path.exists() else {}


def row(root, slot):
    folder = root / f"{slot['slot']:02}-{slot['task']}"
    result = read(folder/'result.json')
    if not result and (folder/'start.json').exists():
        result = {'outcome': 'unfinished'}
    trace = read(folder/'trace.json')
    usage = trace.get('tokens') or {}
    changes = trace.get('changes')
    return {**slot, **result,
            'tokens':usage.get('total'), 'cache_read':usage.get('cache_read'),
            'cache_write':usage.get('cache_write'), 'tool_calls':trace.get('tool_calls'),
            'failed_tools':trace.get('tool_errors'), 'retries':trace.get('retries'),
            'failed_commands':sum(c['tool']=='bash' and bool(c['failed'] or c['error']) for c in trace['calls']) if 'calls' in trace else None,
            'candidate_lookups':(trace.get('engine_lookups') or {}).get('count'),
            'files':len(changes) if changes is not None else None,
            'lines':sum(c['added']+c['removed'] for c in changes) if changes is not None and all(c['added'] is not None and c['removed'] is not None for c in changes) else None,
            'warm_ms':trace.get('warm_ms'), 'accept_ms':(trace.get('accept') or {}).get('ms'),
            'failures':[failure['check'] for failure in (trace.get('accept') or {}).get('failed',[]) ] if trace.get('accept') else None}


def summarize(rows):
    accepted = sum(r['outcome']=='accepted' for r in rows)
    result = {'accepted':accepted, 'attempted':sum(r['outcome']!='not_started' for r in rows),
              'timeouts':sum(r['outcome']=='timed_out' for r in rows)}
    for metric in ('tokens','wall_ms','tool_calls','cache_read','cache_write','retries','failed_commands','candidate_lookups','warm_ms','accept_ms','files','lines'):
        values = [r[metric] for r in rows if r[metric] is not None]
        result[metric] = {'n':len(values), 'median':median(values) if values else None}
        if metric in ('tokens','wall_ms','tool_calls'):
            result[metric]['per_verified'] = sum(values)/accepted if accepted and len(values)==len(rows) else None
    return result


def report(root):
    manifest = read(root/'manifest.json')
    rows = [row(root,slot) for slot in manifest['slots']]
    groups = {task:summarize([r for r in rows if r['task']==task]) for task in sorted({r['task'] for r in rows})}
    forecast = {'attempts':132,'unsampled':['Defold','Godot'], 'agent_hours_limit':132*manifest['timeout_s']/3600,
                'hard_token_limit':None,'soft_stop_sum':132*manifest['soft_stop_tokens']}
    for metric in ('tokens','wall_ms'):
        values = [r[metric] for r in rows if r[metric] is not None]
        forecast[metric] = {'n':len(values), 'min_median_max_times_132':[132*f(values) for f in (min,median,max)] if values else None}
    return {'rows':rows, 'groups':groups, 'illustrative_6b_only':forecast}


if __name__=='__main__':
    print(json.dumps(report(Path(sys.argv[1])),indent=2))

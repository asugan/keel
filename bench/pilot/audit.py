"""Reconcile Pi's individual responses against the runner, not just its last model."""
import json
import re
from collections import Counter

MODEL = 'cliproxy-openai/gpt-6-luna'
THINKING = 'xhigh'
FIELDS = {'input': 'input', 'output': 'output', 'cacheRead': 'cache_read', 'cacheWrite': 'cache_write'}


def duration_group(call):
    # Whole commands, never infer compiler time from a build nested in a test.
    if call['tool'] != 'bash':
        return 'other'
    cmd = call['input'].strip()
    if re.search(r'[;&|`$()\n…]', cmd):
        return 'mixed'
    if re.match(r'^(cargo (build|check)|npm run build|npx (tsc|vite build)|keel web build)\b', cmd):
        return 'build'
    if re.match(r'^(keel verify|cargo test|npm (test|run verify)|npx playwright test)\b', cmd):
        return 'verification'
    return 'other'


def audit(entries, trace):
    totals = Counter()
    durations = Counter()
    requests = 0
    pending = {}
    intervals = []
    failures = []
    calls = trace['calls']
    count = 0
    for line, entry in enumerate(entries, 1):
        kind = entry['type']
        if kind == 'model_change' and f"{entry['provider']}/{entry['modelId']}" != MODEL:
            raise ValueError(f'{line}: model changed')
        if kind == 'thinking_level_change' and entry['thinkingLevel'] != THINKING:
            raise ValueError(f'{line}: reasoning changed')
        if kind in ('usage', 'compaction'):
            # Not necessarily attributable to a model in Pi's log.
            raise ValueError(f'{line}: {kind} needs manual usage reconciliation')
        if kind != 'message':
            continue
        msg = entry['message']
        role = msg['role']
        if role not in ('assistant', 'toolResult'):
            continue
        if role == 'assistant':
            if f"{msg['provider']}/{msg['model']}" != MODEL or msg['thinkingLevel'] != THINKING:
                raise ValueError(f'{line}: wrong model or reasoning')
            if msg['stopReason'] not in ('toolUse', 'stop', 'length'):
                raise ValueError(f'{line}: provider interruption')
            usage = msg['usage']
            values = {key: usage[key] for key in FIELDS}
            if any(type(v) is not int or v < 0 for v in values.values()):
                raise ValueError(f'{line}: invalid token count')
            total = sum(values.values())
            if not total or total != usage['totalTokens']:
                raise ValueError(f'{line}: inconsistent usage')
            totals.update(values)
            requests += 1
            group = 'model'
            for block in msg['content']:
                if block['type'] == 'toolCall':
                    if block['id'] in pending or calls[count]['tool'] != block['name']:
                        raise ValueError(f'{line}: tool mismatch')
                    pending[block['id']] = count
                    count += 1
        else:
            i = pending.pop(msg['toolCallId'])
            call = calls[i]
            group = duration_group(call)
            if call['failed'] or msg['isError']:
                # Include shell-only edits, reproductions and intentional negatives.
                # Their intent cannot be established from the exit code.
                failures.append(i + 1)
        ms = msg['durationMs']
        if type(ms) is not int or ms < 0:
            raise ValueError(f'{line}: invalid duration')
        start = msg['timestamp'] - (ms if role == 'toolResult' else 0)
        intervals.append((start, start + ms))
        durations[group] += ms
    if not requests or requests != trace['requests'] or count != len(calls):
        raise ValueError('incomplete request or call count')
    if pending and trace['outcome'] not in ('timed_out', 'token_limit'):
        raise ValueError('unfinished tool calls')
    if any(totals[k] != trace['tokens'][v] for k, v in FIELDS.items()) or sum(totals.values()) != trace['tokens']['total']:
        raise ValueError('trace token mismatch')
    end = busy = 0
    for start, finish in sorted(intervals):
        busy += max(0, finish - max(start, end))
        end = max(end, finish)
    return {**{f'{key}_ms': durations[key] for key in ('model', 'build', 'verification', 'mixed', 'other')},
            'busy_ms': busy, 'overlap_ms': sum(durations.values()) - busy,
            'unfinished_tools': len(pending), 'review_calls': sorted(failures)}


def reconcile_session(folder, trace):
    session, = (folder/'session').glob('*.jsonl')
    with session.open() as lines:
        return audit((json.loads(line) for line in lines if line.strip()), trace)

"""Offline v3 regression checks. Never start Pi, Chrome or a paid campaign."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from audit import audit, reconcile_session
from campaign import attempt, validate_cases
from report import row
from plan import digest


def response():
    return {'type': 'message', 'message': {
        'role': 'assistant', 'provider': 'cliproxy-openai', 'model': 'gpt-6-luna',
        'thinkingLevel': 'xhigh', 'timestamp': 100, 'durationMs': 40, 'stopReason': 'stop',
        'content': [], 'usage': {'input': 5, 'cacheRead': 10, 'cacheWrite': 3,
                                 'output': 4, 'reasoning': 2, 'totalTokens': 22}}}


def trace():
    return {'calls': [], 'requests': 1, 'outcome': 'accepted', 'tokens': {
        'input': 5, 'output': 4, 'cache_read': 10, 'cache_write': 3, 'total': 22}}


class Pilot(unittest.TestCase):
    def test_every_response(self):
        self.assertEqual(audit([response()], trace())['model_ms'], 40)
        for field, value in [('provider', 'fallback'), ('model', 'other'), ('thinkingLevel', 'low'),
                             ('usage', {}), ('usage', dict(response()['message']['usage'], totalTokens=0))]:
            item = response()
            item['message'][field] = value
            with self.subTest(field=field), self.assertRaises((ValueError, KeyError)):
                audit([item], trace())
        with self.assertRaisesRegex(ValueError, 'model changed'):
            audit([{'type':'model_change','modelId':'other','provider':'other'}, response()], trace())
        mismatch = trace()
        mismatch['tokens']['total'] += 1
        with self.assertRaisesRegex(ValueError, 'token mismatch'):
            audit([response()], mismatch)

    def test_interruptions_are_not_free_attempts(self):
        for reason in ('429', '503', 'connection reset'):
            item = response()
            item['message'].update(stopReason='error', errorMessage=reason)
            with self.assertRaisesRegex(ValueError, 'provider interruption'):
                audit([item], trace())
        with TemporaryDirectory() as tmp, self.assertRaises(ValueError):
            reconcile_session(Path(tmp), trace())

    def test_parallel_tools_and_shell_failures(self):
        request = response()
        t = trace()
        entries = [request]
        for i, cmd in enumerate(('cargo build', 'npm run verify', 'python fix.py && cargo test')):
            request['message']['content'].append({'type':'toolCall', 'id':str(i), 'name':'bash'})
            entries.append({'type':'message', 'message':{'role':'toolResult', 'toolCallId':str(i),
                            'timestamp':160, 'durationMs':20, 'isError':i != 0}})
            t['calls'].append({'tool':'bash','failed':None,'input':cmd})
        result = audit(entries, t)
        self.assertEqual(result['busy_ms'], 60)
        self.assertEqual(result['overlap_ms'], 40)
        for key in ('build_ms','verification_ms','mixed_ms'):
            self.assertEqual(result[key], 20)
        self.assertEqual(result['review_calls'], [2,3])

    def test_review_and_evidence(self):
        slot = dict(slot=1, task='example', outcome='not_started', tokens=None)
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            folder = root/'01-example'
            folder.mkdir()
            path = folder/'trace.json'
            path.write_text(json.dumps(trace()))
            result = dict(outcome='accepted', tokens=22, review_calls=[1,2], evidence={'trace.json':digest(path)})
            (folder/'result.json').write_text(json.dumps(result))
            self.assertIsNone(row(root,slot,True)['retries'])
            (folder/'review.json').write_text(json.dumps({'1':'negative', '2':'retry'}))
            self.assertEqual(row(root,slot,True)['retries'], 1)
            path.write_text('{}')
            with self.assertRaisesRegex(ValueError, 'Changed evidence'):
                row(root,slot,True)

    def test_campaign_rejects_broken_browser_or_missing_usage(self):
        slot = dict(slot=1, task='6a-b06-keel', outcome='not_started', tokens=None)
        for missing in (False, True):
            with TemporaryDirectory() as tmp:
                root = Path(tmp)
                def fake_run(cmd, **kwargs):
                    if cmd[0] == 'systemd-run':
                        return unittest.mock.Mock(returncode=124)
                    dst = cmd[cmd.index('--out') + 1]
                    t = dict(trace(), task=slot['task'], wall_ms=60, start_tree='tree',
                             model='cliproxy-openai/gpt-6-luna', thinking='xhigh',
                             context=dict(tools=['bash','read','write','edit']), before=dict(passed=True))
                    (dst/'trace.json').write_text(json.dumps(t))
                    if not missing:
                        (dst/'session').mkdir()
                        (dst/'session/a.jsonl').write_text(json.dumps(response()))
                    return unittest.mock.Mock(returncode=0)
                with patch('campaign.subprocess.run', fake_run), patch('builtins.print'):
                    result = attempt(root, root/'game', slot)
                self.assertEqual(result['outcome'], 'invalid_measurement' if missing else 'chrome_failed')
                self.assertIsNone(result['tokens'])
                self.assertIsNone(row(root,slot,True)['tokens'])

    def test_missing_calibration(self):
        name = '6a-b06-keel'
        for cases in ([], [{'case':'reference','accepted':True}]):
            with self.assertRaises(ValueError):
                validate_cases(name, dict(task=name, error=None, cases=cases))


if __name__ == '__main__':
    unittest.main()

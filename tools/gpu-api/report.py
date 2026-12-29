"""Validate the complete matrix before reporting per-trial statistics in microseconds."""
import csv
import json
import math
import statistics
import sys

from nv_drm import W, H
from run import CASES, PROFILES, HZ, TRIALS


def p95(series):
    return sorted(series)[math.ceil(.95 * len(series)) - 1]


def summarize(job):
    frames = job['samples']
    if len(frames) != (HZ | 1) or job['cpu'] <= 0:
        raise ValueError('invalid frame count or CPU time')
    late, submit, submit_wall, wait, elapsed, gpu = zip(*frames, strict=True)
    if min(map(min, frames)) < 0 or any((x > 0) != job['profile'] for x in gpu):
        raise ValueError('invalid time or profiling mode')
    n = len(frames)
    row = dict(api=job['api'], width=W, height=H, hz=HZ,
               damage='strip' if job['strip'] else 'full', profile=int(job['profile']),
               trial=job['trial'], frames=n)
    for name, time in [('cpu', job['cpu'] / n),
                       ('submit_cpu', statistics.mean(submit)),
                       ('wait_cpu', statistics.mean(wait)),
                       ('submit_p95', p95(submit_wall)),
                       ('elapsed_p50', statistics.median(elapsed)), ('elapsed_p95', p95(elapsed)),
                       ('gpu_p50', statistics.median(gpu)), ('gpu_p95', p95(gpu))]:
        row[name] = round(time / 1000, 3) if job['profile'] or not name.startswith('gpu_') else ''
    row['past_period'] = sum((a + b) * HZ > 10**9 for a, b in zip(late, elapsed))
    return row


if __name__ == '__main__':
    expected = {(api, W, H, HZ, strip, profile, trial)
                for profile, apis in [(False, CASES), (True, PROFILES)]
                for api in apis for strip in (0, 1) for trial in range(TRIALS)}
    expected.update(('empty', W, H, HZ, 0, False, trial) for trial in range(TRIALS))
    rows = []
    for line in sys.stdin:
        job = json.loads(line)
        expected.remove(tuple(job[key] for key in ('api', 'width', 'height', 'hz', 'strip', 'profile', 'trial')))
        rows.append(summarize(job))
    if expected:
        raise ValueError(f'missing trials {expected}')
    writer = csv.DictWriter(sys.stdout, fieldnames=rows[0].keys(), lineterminator='\n')
    writer.writeheader()
    writer.writerows(rows)

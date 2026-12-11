"""Packaged MCP investigation gates using only synthetic local history.

Run check_bundle.py and check_ingestion.py too. Optional --compare-worker and
--vajra exercise real operator-installed executables, never simulated replies.
"""
import argparse
import json
import os
from pathlib import Path
import select
import subprocess
import tempfile
import time
from zipfile import ZipFile

from check_ingestion import Client, SHIM


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('bundle', type=Path)
    parser.add_argument('--compare-worker', type=Path)
    parser.add_argument('--vajra', type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        extension = root / 'extension'
        with ZipFile(args.bundle) as archive:
            archive.extractall(extension)
            config = json.loads(archive.read('manifest.json'))['server']['mcp_config']
        binary = extension / config['platform_overrides']['linux']['command'].removeprefix('${__dirname}/')
        binary.chmod(0o755)
        env = dict(os.environ)
        env.pop('LD_PRELOAD', None)
        env.update({k: v.replace('${__dirname}', str(extension)).replace('${user_config.catalog}', '')
                    for k, v in config['env'].items()})
        repo = root / 'synthetic'
        repo.mkdir()
        def git(*command):
            return subprocess.check_output(['git', '-C', str(repo), *command], text=True).strip()
        git('init', '-q')
        git('config', 'user.name', 'Synthetic Investigator')
        git('config', 'user.email', 'synthetic@example.invalid')
        for name, content in {'before.py': 'def existing(): pass\n',
                              'module.py': 'def existing(): pass\ndef added(): pass\n',
                              'before.json': '{"a":1}', 'after.json': '{"a":1,"b":2}'}.items():
            (repo / name).write_text(content)
        git('add', '.')
        git('commit', '-qm', 'synthetic base')
        base = git('rev-parse', 'HEAD')
        branch = git('symbolic-ref', '--short', 'HEAD')
        git('checkout', '-qb', 'feature')
        (repo / 'feature.txt').write_text('synthetic feature\n')
        git('add', '.')
        git('commit', '-qm', 'synthetic feature')
        fix = git('rev-parse', 'HEAD')
        git('checkout', '-q', branch)
        git('merge', '--no-ff', '-qm', 'Merge pull request #1 from synthetic/feature', 'feature')
        git('tag', 'release')
        tip = git('rev-parse', 'HEAD')
        bare = root / 'noncommit.git'
        subprocess.run(['git', 'init', '--bare', '-q', str(bare)], check=True)
        blob = subprocess.check_output(['git', '-C', str(bare), 'hash-object', '-w', '--stdin'],
                                       input=b'synthetic noncommit root').decode().strip()
        subprocess.run(['git', '-C', str(bare), 'update-ref', 'refs/tags/blob', blob], check=True)
        command = [str(binary), 'mcp', '--allow-repository', f'fixture={repo}',
                   '--allow-repository', f'objects={bare}']
        (root / 'clock.c').write_text(r'''
#define _GNU_SOURCE
#include <dlfcn.h>
#include <time.h>
int clock_gettime(clockid_t clock, struct timespec *ts) {
    static int (*real)(clockid_t, struct timespec *);
    if (!real) real = dlsym(RTLD_NEXT, "clock_gettime");
    if (clock == CLOCK_REALTIME) { ts->tv_sec = 1700000000; ts->tv_nsec = 0; return 0; }
    return real(clock, ts);
}
''')
        subprocess.run(['cc', '-shared', '-fPIC', '-o', str(root / 'clock.so'),
                        str(root / 'clock.c'), '-ldl'], check=True)
        basic = Client(command, root, dict(env, LD_PRELOAD=str(root / 'clock.so')))
        try:
            assert basic.parsed('list_local_repositories')[0]['github_enabled'] is False
            assert basic.call('capture_repository', repository=str(repo)).get('isError')
            objects_meta = basic.parsed('capture_repository', repository='objects', all_refs=True)
            assert objects_meta['graph_published'] is False and objects_meta['id'] is None
            objects = basic.parsed('analyze_snapshot', snapshot=objects_meta['snapshot'],
                                   operation={'kind': 'list_objects', 'object_type': 'blob'})
            assert objects['total'] == 1
            assert bytes.fromhex(basic.parsed('read_captured_payload', snapshot=objects_meta['snapshot'],
                                             payload=objects['items'][0]['payload'])['bytes']) == b'synthetic noncommit root'
            meta = basic.parsed('capture_repository', repository='fixture', all_refs=True)
            snapshot = meta['snapshot']
            aliases = basic.parsed('list_local_repositories')
            assert snapshot in {s['snapshot'] for alias in aliases for s in alias['snapshots']}
            def analyze(kind, **options):
                return basic.parsed('analyze_snapshot', snapshot=snapshot, operation={'kind': kind, **options})
            assert basic.parsed('list_local_refs', repository='fixture', limit=1)['next_offset'] == 1
            info = analyze('snapshot_info')
            assert info['repository'] == 'fixture' and info['roots']
            assert str(repo) not in json.dumps(info)
            commits = analyze('search_commits', query='synthetic', limit=1)
            assert commits['total'] == 3 and commits['next_offset'] == 1
            files = analyze('inspect_commit', commit=base)['items'][0]['files']
            payloads = {bytes.fromhex(f['name_hex']).decode(): f['payload'] for f in files}
            assert bytes.fromhex(basic.parsed('read_captured_payload', snapshot=snapshot,
                                             payload=payloads['before.py'])['bytes']) == b'def existing(): pass\n'
            architecture = analyze('architecture', before=payloads['before.py'], after=payloads['module.py'])
            assert architecture['status'] == 'measured' and architecture['added_count'] == 1
            details = basic.parsed('read_captured_payload', snapshot=snapshot, payload=architecture['details_raw_id'])
            assert 'added' in bytes.fromhex(details['bytes']).decode()
            for operation in ({'kind': 'measure'}, {'kind': 'compare_json', 'batches': []},
                              {'kind': 'github_enrich', 'pr': [1]},
                              {'kind': 'replay', 'path': '../private'}, {'kind': 'replay', 'path': '/etc/passwd'},
                              {'kind': 'inspect_commit', 'commit': '0' * 40}):
                assert basic.call('analyze_snapshot', snapshot=snapshot, operation=operation).get('isError')
            assert basic.call('read_captured_payload', snapshot=snapshot, payload='../private').get('isError')
            assert analyze('index')['commits'] == 3
            newer = basic.parsed('capture_repository', repository='fixture', all_refs=True)
            assert newer['snapshot'] == snapshot, 'wall-clock fixture must force a repeated content ID'
            incremental = basic.parsed('analyze_snapshot', snapshot=newer['snapshot'], operation={
                'kind': 'index', 'base': snapshot})
            assert incremental['reused_commits'] == 3
            assert basic.call('analyze_snapshot', snapshot=snapshot, operation={
                'kind': 'index', 'base': '0' * 64}).get('isError')
            history = analyze('history', path='feature.txt')
            assert history == analyze('replay', path='feature.txt', expect=history['digest'])
            assert analyze('trace_release', path='feature.txt', fix=fix, reference='refs/tags/release')
            timeline = analyze('developer_timeline')
            assert timeline['algorithm'] == 'kilo.developer-timeline.v1'
            assert len(timeline['events']) == 1
            packed = analyze('graph_pack')
            assert packed['events'] == 1
            assert basic.parsed('read_graph', graph=packed['id'], collection='events')['total'] == 1
            assert analyze('developer_timeline', attribution=True)['commits_in_window'] == 3
        finally:
            basic.close()
        fresh = Client(command, root, env)
        try:
            assert all(not alias['snapshots'] for alias in fresh.parsed('list_local_repositories'))
            assert fresh.call('analyze_snapshot', snapshot=snapshot, operation={'kind': 'index'}).get('isError')
            assert fresh.call('read_captured_payload', snapshot=snapshot, payload=payloads['before.py']).get('isError')
            assert fresh.call('read_graph', graph=packed['id'], collection='events').get('isError')
        finally:
            fresh.close()
        integrations = command + ['--allow-github-repository', 'fixture=synthetic/fixture']
        if args.compare_worker:
            integrations += ['--compare-worker', str(args.compare_worker.resolve())]
        if args.vajra:
            integrations += ['--vajra', str(args.vajra.resolve())]
        client = Client(integrations, root, env)
        try:
            meta = client.parsed('capture_repository', repository='fixture', all_refs=True)
            def external(kind, **options):
                return client.parsed('analyze_snapshot', snapshot=meta['snapshot'], operation={'kind': kind, **options})
            files = external('inspect_commit', commit=tip)['items'][0]['files']
            blobs = {bytes.fromhex(f['name_hex']).decode(): f['payload'] for f in files}
            external('developer_timeline')
            enriched = external('github_enrich', pr=[1], offline=True)
            assert enriched['requests_sent'] == 0
            assert enriched['coverage'][0]['status'] == 'offline_cache_miss'
            external('developer_timeline', observations=enriched['observations_raw_id'])
            if args.compare_worker:
                report = external('compare_json', batches=[[blobs['before.json'], blobs['after.json']]])
                batch, = report['result']['batches']
                assert batch['status'] == 'measured' and batch['distinct_primitives'] == 2
                assert batch['universal_primitives'] == 1
            if args.vajra:
                report = external('measure')
                assert report['commits'] == 3 and report['mean_parent_count'] == 1
        finally:
            client.close()
        analysis_cancellation(command, root, env, payloads['before.py'])
        print('PASS packaged capture/all-refs, search/inspect/blob authorization, index/history/replay, '
              'release trace, timelines/graph-pack, architecture, integration denial/offline scopes, '
              f'compare={bool(args.compare_worker)}, measure={bool(args.vajra)}, analysis cancellation/privacy')


def analysis_cancellation(command, root, env, payload):
    armed = root / 'armed'
    suffix = '/objects/' + payload[:2] + '/' + payload[2:]
    shim = SHIM.replace('static void gate(const char *path)', 'static void gate(const char *path, int flags)')
    shim = shim.replace('gate(path);', 'gate(path, flags);')
    shim = shim.replace('if (target && !strcmp(target, path)) {', '''
    const char *suffix = getenv("KAONA_TEST_SUFFIX");
    const char *arm = getenv("KAONA_TEST_ARM");
    int matches = suffix && strlen(path) >= strlen(suffix) && !strcmp(path + strlen(path) - strlen(suffix), suffix);
    if (((target && !strcmp(target, path)) || (matches && arm && !access(arm, F_OK))) && (flags & O_ACCMODE) == O_RDONLY) {
        static int seen;
        const char *skip = getenv("KAONA_TEST_SKIP");
        if (skip && seen++ < atoi(skip)) return;''')
    (root / 'gate.c').write_text(shim)
    subprocess.run(['cc', '-shared', '-fPIC', '-o', str(root / 'gate.so'), str(root / 'gate.c'), '-ldl'], check=True)
    ready_r, ready_w = os.pipe()
    release_r, release_w = os.pipe()
    gated = dict(env, LD_PRELOAD=str(root / 'gate.so'), KAONA_TEST_SUFFIX=suffix,
                 KAONA_TEST_ARM=str(armed), KAONA_TEST_SKIP='1', KAONA_TEST_READY=str(ready_w), KAONA_TEST_RELEASE=str(release_r))
    client = Client(command, root, gated, (ready_w, release_r))
    try:
        meta = client.parsed('capture_repository', repository='fixture', all_refs=True)
        armed.touch()
        request = client.begin('tools/call', {'name': 'analyze_snapshot', 'arguments': {
            'snapshot': meta['snapshot'], 'operation': {'kind': 'index'}}})
        assert select.select([ready_r], [], [], 30)[0], 'analysis never reached retained object'
        assert os.read(ready_r, 1) == b'x'
        client.send({'method': 'notifications/cancelled', 'params': {'requestId': request}})
        busy = client.call('capture_repository', repository='fixture')
        assert busy.get('isError') and 'busy' in str(busy)
        before = client.parsed('list_repositories')
        armed.unlink()
        os.write(release_w, b'x')
        deadline = time.monotonic() + 30
        while True:
            probe = client.call('list_local_refs', repository='fixture')
            if not probe.get('isError'):
                break
            assert 'busy' in str(probe) and time.monotonic() < deadline
        assert client.parsed('list_repositories') == before
        assert client.call('analyze_snapshot', snapshot=meta['snapshot'], operation={
            'kind': 'history', 'path': 'module.py'}).get('isError'), 'cancelled index was published'
        client.parsed('analyze_snapshot', snapshot=meta['snapshot'], operation={'kind': 'index'})
        history = client.parsed('analyze_snapshot', snapshot=meta['snapshot'], operation={'kind': 'history', 'path': 'module.py'})
        assert history['result']['facts']
    finally:
        armed.unlink(missing_ok=True)
        os.write(release_w, b'xxxxxxxx')
        client.close()
        for fd in (ready_r, ready_w, release_r, release_w):
            os.close(fd)


if __name__ == '__main__':
    main()

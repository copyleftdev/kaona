"""Linux packaged MCP cancellation/privacy regression. Needs cc, git, dynamic libc.

A test-only LD_PRELOAD interposer gates opening one reachable loose Git blob.
The real capture worker is inside libgit2 when cancellation is delivered; no
production hook, large-history race, arbitrary sleep, or private data is used.
Run: python3 tools/check_ingestion.py path/to/kaona-forensics-0.1.0.mcpb
"""
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading
import time
import uuid
from zipfile import ZipFile

SHIM = r'''
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static void gate(const char *path) {
    const char *target = getenv("KAONA_TEST_OBJECT");
    if (target && !strcmp(target, path)) {
        int ready = atoi(getenv("KAONA_TEST_READY"));
        int release = atoi(getenv("KAONA_TEST_RELEASE"));
        char byte = 'x';
        if (write(ready, &byte, 1) != 1 || read(release, &byte, 1) != 1) _exit(91);
    }
}
#define WRAP(name) \
int name(const char *path, int flags, ...) { \
    static int (*real)(const char *, int, ...); \
    if (!real) real = dlsym(RTLD_NEXT, #name); \
    mode_t mode = 0; \
    if (flags & O_CREAT) { va_list args; va_start(args, flags); mode = va_arg(args, int); va_end(args); } \
    gate(path); \
    return real(path, flags, mode); \
}
WRAP(open)
WRAP(open64)
'''


class Client:
    def __init__(self, command, cwd, env, pass_fds=()):
        self.proc = subprocess.Popen(command, cwd=cwd, env=env, pass_fds=pass_fds,
                                     stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        assert self.proc.stdin is not None and self.proc.stdout is not None
        self.seq = 0
        self.replies = queue.Queue()
        def reader():
            assert self.proc.stdout is not None
            for line in self.proc.stdout:
                self.replies.put(json.loads(line))
            self.replies.put(None)
        threading.Thread(target=reader, daemon=True).start()
        self.request('initialize', {'protocolVersion': '2025-11-25', 'capabilities': {},
                                   'clientInfo': {'name': 'ingestion-regression', 'version': '1'}})
        self.send({'method': 'notifications/initialized'})

    def send(self, message):
        assert self.proc.stdin is not None
        self.proc.stdin.write(json.dumps({'jsonrpc': '2.0', **message}) + '\n')
        self.proc.stdin.flush()

    def begin(self, method, params):
        self.seq += 1
        self.send({'id': self.seq, 'method': method, 'params': params})
        return self.seq

    def request(self, method, params):
        wanted = self.begin(method, params)
        deadline = time.monotonic() + 30
        while True:
            reply = self.replies.get(timeout=max(.01, deadline - time.monotonic()))
            assert reply is not None, 'server exited'
            if reply.get('id') == wanted:
                assert 'error' not in reply, reply
                return reply['result']

    def call(self, name, **arguments):
        return self.request('tools/call', {'name': name, 'arguments': arguments})

    def parsed(self, name, **arguments):
        result = self.call(name, **arguments)
        assert not result.get('isError'), result
        return json.loads(result['content'][0]['text'])

    def close(self):
        assert self.proc.stdin is not None
        self.proc.stdin.close()
        try:
            assert self.proc.wait(timeout=15) == 0
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait()
            raise


def main():
    assert sys.platform == 'linux', 'deterministic interposer is Linux-only'
    bundle = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        root = tmp / 'extension'
        with ZipFile(bundle) as archive:
            archive.extractall(root)
            config = json.loads(archive.read('manifest.json'))['server']['mcp_config']
        relative = config['platform_overrides']['linux']['command'].removeprefix('${__dirname}/')
        binary = root / relative
        binary.chmod(0o755)
        env = dict(os.environ)
        env.pop('LD_PRELOAD', None)
        env.update({k: v.replace('${__dirname}', str(root)).replace('${user_config.catalog}', '')
                    for k, v in config['env'].items()})
        repo = tmp / 'repo'
        repo.mkdir()
        def git(*args):
            return subprocess.check_output(['git', '-C', str(repo), *args], text=True).strip()
        git('init', '-q')
        marker = 'synthetic-private-' + uuid.uuid4().hex
        (repo / marker).write_text(marker)
        git('add', marker)
        git('-c', f'user.name={marker}', '-c', 'user.email=synthetic@example.invalid',
            'commit', '-qm', marker)
        blob = git('rev-parse', f'HEAD:{marker}')
        target = repo / '.git' / 'objects' / blob[:2] / blob[2:]
        (tmp / 'gate.c').write_text(SHIM)
        subprocess.run(['cc', '-shared', '-fPIC', '-o', str(tmp / 'gate.so'),
                        str(tmp / 'gate.c'), '-ldl'], check=True)
        ready_r, ready_w = os.pipe()
        release_r, release_w = os.pipe()
        gated_env = dict(env, LD_PRELOAD=str(tmp / 'gate.so'), KAONA_TEST_OBJECT=str(target),
                         KAONA_TEST_READY=str(ready_w), KAONA_TEST_RELEASE=str(release_r))
        command = [str(binary), *config['args'], '--allow-repository', f'fixture={repo}']
        client = Client(command, tmp, gated_env, (ready_w, release_r))
        try:
            before = client.parsed('list_repositories')
            request = client.begin('tools/call', {'name': 'ingest_repository',
                                                 'arguments': {'repository': 'fixture'}})
            import select
            assert select.select([ready_r], [], [], 30)[0], 'capture never reached gated blob'
            assert os.read(ready_r, 1) == b'x'
            client.send({'method': 'notifications/cancelled', 'params': {'requestId': request}})
            # This response is a protocol-processing barrier after cancellation.
            busy = client.call('ingest_repository', repository='fixture')
            assert busy.get('isError') and 'busy' in str(busy), busy
            assert client.parsed('list_repositories') == before
            os.write(release_w, b'x')
            # The worker exits only after the full real capture/build/verification.
            # An invalid revision probes the slot without adding a graph.
            deadline = time.monotonic() + 30
            while True:
                probe = client.call('ingest_repository', repository='fixture', revision='missing-revision')
                assert probe.get('isError'), probe
                if 'busy' not in str(probe):
                    break
                assert time.monotonic() < deadline, 'worker did not exit'
            assert client.parsed('list_repositories') == before
            # The interposer also gates the next successful ingest.
            os.write(release_w, b'x')
            meta = client.parsed('ingest_repository', repository='fixture')
            graph = meta['id']
            events = client.parsed('read_graph', graph=graph, collection='events')
            event = client.parsed('read_event', graph=graph, ordinal=events['items'][0][0])
            assert bytes.fromhex(event['author_name_hex']).decode() == marker
            assert len(client.parsed('list_repositories')) == len(before) + 1
        finally:
            # Always unblock capture, including when testing a broken binary.
            os.write(release_w, b"xxxxxxxx")
            client.close()
            for fd in (ready_r, ready_w, release_r, release_w):
                os.close(fd)
        fresh = Client(command, tmp, env)
        try:
            assert fresh.parsed('list_repositories') == before
            assert fresh.call('read_graph', graph=graph, collection='events').get('isError')
            assert fresh.call('read_event', graph=graph, ordinal=0).get('isError')
            assert marker not in json.dumps(fresh.parsed('list_repositories'))
        finally:
            fresh.close()
        # Neither packaged catalog nor artifact is modified by session ingestion.
        with ZipFile(bundle) as archive:
            assert all(marker.encode() not in archive.read(name) for name in archive.namelist())
        print('PASS packaged capture cancellation, busy-until-worker-exit, unchanged catalog, '
              'same-session marker evidence, fresh-session graph/evidence isolation')


if __name__ == '__main__':
    main()

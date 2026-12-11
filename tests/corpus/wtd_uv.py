"""Exercise two measured WTD batches and an unsupported input on retained uv objects."""
import json
from pathlib import Path
import subprocess
import sys


def main(cache, kaona, worker):
    cache = Path(cache)
    repo = cache / 'uv.git'
    store = cache / 'evidence'
    snapshot = json.loads((cache / 'uv-history.json').read_text())['result']['snapshot']
    def read(ident):
        return json.loads((store / 'objects' / ident[:2] / ident[2:]).read_bytes())
    inventory = read(read(snapshot)['body']['inventory'])['body']['entries']
    payloads = {item['oid']: item['payload'] for item in inventory}
    def payload(spec):
        oid = subprocess.check_output(['git','-C',repo,'rev-parse',spec], text=True).strip()
        return payloads['sha1:' + oid]
    commit = '2586f655bbf650a9797c8f88b6d9066eefe7a3dc'
    old = payload(commit + '^:assets/badge/v0.json')
    new = payload(commit + ':assets/badge/v0.json')
    unsupported = payload(commit + ':Cargo.toml')
    args = [kaona, 'compare-json', '--store', store, '--worker', worker,
            '--batch', old+','+new, '--batch', new+','+new, '--batch', old+','+unsupported]
    receipt = json.loads(subprocess.check_output(args))
    if receipt['result'] != read(receipt['receipt_raw_id']):
        raise ValueError('receipt failed round trip')
    changed, equal, skipped = receipt['result']['batches']
    for result, sources in [(changed, [old, new]), (equal, [new, new])]:
        if result['status'] != 'measured' or [v['payload'] for v in result['inputs']] != sources:
            raise ValueError('unexpected coverage')
        expected = {}
        for slot, ident in enumerate(sources):
            for key, value in read(ident).items():
                if type(value) not in (str, int):
                    raise ValueError('unexpected badge fixture type')
                expected.setdefault(key+'='+str(value), []).append(slot)
        report = read(result['report_raw_id'])
        actual = {p['canonical']: [o['artifact'] for o in p['occurrences']] for p in report['primitives']}
        if actual != expected:
            raise ValueError('worker facts differ from independently parsed badge JSON')
    if skipped['status'] != 'unresolved' or skipped['inputs'][1]['reason'] != 'invalid_or_non_object_json':
        raise ValueError('unsupported batch was scored')
    print('PASS uv badge rename, identical-blob control and unsupported input')
    print('Changed batch:', changed['distinct_primitives'], 'distinct,',
          changed['universal_primitives'], 'common to both')


if __name__ == '__main__':
    main(*sys.argv[1:])

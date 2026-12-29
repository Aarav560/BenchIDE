"""Writes crates/bench-engine/src/headers.txt: the headers of libraries that their authors do not list.

Arduino's list of libraries names no headers for half of them, and often not all for the rest. This reads the table of contents at
the end of each archive, 64 KB at most, on Arduino's download server. Run it before a release:

    python3 tools/headers.py ~/.arduino15/library_index.json
"""

import concurrent.futures as cf
import json
import re
import struct
import sys
import time
import urllib.request
from pathlib import Path

d=json.load(open(sys.argv[1], encoding='utf8'))['libraries']
key=lambda v:[int(x) if x.isdigit() else -1 for x in re.split(r'[.\-+]',v)]
L={}
for l in d:
    if l['name'] not in L or key(l['version'])>key(L[l['name']]['version']): L[l['name']]=l
N=65536
def names(l):
    size=l['size']
    def get(a,b):
        r=urllib.request.Request(l['url'],headers={'Range':f'bytes={a}-{b}','User-Agent':'library-header-list'})
        with urllib.request.urlopen(r,timeout=30) as f: return f.status,f.read()
    start=max(0,size-N); st,data=get(start,size-1)
    if st!=206: start=0 if len(data)==size else start
    e=data.rfind(b'PK\5\6')
    cnt,clen,coff=struct.unpack('<HII',data[e+10:e+20])
    if coff<start: st,data=get(coff,size-1); start=coff
    z=data[coff-start:]; out=[];p=0
    for _ in range(cnt):
        if z[p:p+4]!=b'PK\1\2': break
        a,b,c=struct.unpack('<HHH',z[p+28:p+34]); out.append(z[p+46:p+46+a].decode('utf8','replace')); p+=46+a+b+c
    return out,len(data)
def public(ns):
    ns=[n.split('/',1)[1] for n in ns if '/' in n]
    src=any(re.match(r'src/.',n) for n in ns) and 'library.properties' in ns
    return sorted({n[4:] if src else n for n in ns if re.fullmatch((r'src/' if src else '')+r'[^/]+\.(h|hpp|hh)',n)})
OUT = Path(__file__).resolve().parent.parent / 'crates/bench-engine/src/headers.txt'


def read(l):
    for wait in (1, 4, 0):
        try:
            return public(names(l)[0])
        except Exception as e:
            if not wait:
                print(l['name'], repr(e)[:120], file=sys.stderr)
            time.sleep(wait)
    return []


if __name__ == '__main__':
    todo = sorted(L.values(), key=lambda l: l['name'])
    with cf.ThreadPoolExecutor(8) as pool:
        found = list(pool.map(read, todo))
    lines = []
    for l, headers in zip(todo, found):
        listed = {h.strip() for h in l.get('providesIncludes') or []}
        if more := [h for h in headers if ' ' not in h and h not in listed]:
            lines.append(f"{l['name']}\t{' '.join(more)}")
    OUT.write_text('\n'.join(lines) + '\n', encoding='utf8')
    print(len(todo), 'libraries read,', len(lines), 'with headers')

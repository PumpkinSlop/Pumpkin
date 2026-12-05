#!/usr/bin/env python3
"""Headless offline-mode protocol bot for the PumpkinSlop v2 binding handshake.
usage: bot.py PORT PROTOCOL [--no-mod] [--bad-base]"""
import socket, struct, sys, zlib, uuid, time

port, proto = int(sys.argv[1]), int(sys.argv[2])
NO_MOD = "--no-mod" in sys.argv
BAD = "--bad-base" in sys.argv

def vi(n):
    n &= 0xFFFFFFFF; o = b""
    while True:
        b = n & 0x7F; n >>= 7
        if n: o += bytes([b | 0x80])
        else: return o + bytes([b])
def st(s): s = s.encode(); return vi(len(s)) + s

class R:
    def __init__(s, d): s.d, s.i = d, 0
    def vi(s):
        r = sh = 0
        while True:
            b = s.d[s.i]; s.i += 1; r |= (b & 0x7F) << sh; sh += 7
            if not b & 0x80: break
        return r - (1 << 32) if r & (1 << 31) else r
    def take(s, n): v = s.d[s.i:s.i+n]; s.i += n; return v
    def st(s): return s.take(s.vi()).decode()
    def by(s): return s.take(s.vi())
    def u8(s): return s.take(1)[0]
    def f(s): return struct.unpack(">f", s.take(4))[0]
    def i32(s): return struct.unpack(">i", s.take(4))[0]
    def lst(s, fn): return [fn(s) for _ in range(s.vi())]
    def rest(s): return s.d[s.i:]

sock = socket.create_connection(("127.0.0.1", port)); f = sock.makefile("rb")
thr = -1
def rvi():
    r = sh = 0
    while True:
        b = f.read(1)
        if not b: raise EOFError
        b = b[0]; r |= (b & 0x7F) << sh; sh += 7
        if not b & 0x80: return r
def send(pid, body=b""):
    d = vi(pid) + body
    if thr >= 0:
        d = (vi(len(d)) + zlib.compress(d)) if len(d) >= thr else vi(0) + d
    sock.sendall(vi(len(d)) + d)
def recv():
    d = f.read(rvi())
    if thr >= 0:
        r = R(d); n = r.vi(); d = zlib.decompress(r.rest()) if n else r.rest()
    r = R(d); return r.vi(), r

def payload(ch, body): send(2, st(ch) + body)

send(0, vi(proto) + st("127.0.0.1") + struct.pack(">H", port) + vi(2))
send(0, st("protobot") + uuid.uuid3(uuid.NAMESPACE_DNS, "protobot").bytes)
while True:
    pid, r = recv()
    if pid == 3: thr = r.vi()
    elif pid == 2: send(3); break
    elif pid == 0: print("LOGIN KICK", r.rest()); sys.exit(1)
print("config phase")
t0 = time.time()
while True:
    pid, r = recv()
    if pid == 1:
        ch = r.st(); data = r.rest()
        if ch != "pumpkinslop:s2c": print("payload", ch, len(data)); continue
        b = R(data); kind = b.vi()
        print(f"[{time.time()-t0:5.2f}s] pumpkinslop s2c id={kind}")
        if NO_MOD: continue
        if kind == 16:
            req = [b.vi(), b.st()] + [b.vi() for _ in range(5)]
            print("  Requirements", req)
            base = 35723 + (1 if BAD else 0)
            payload("pumpkinslop:c2s", vi(16) + vi(2) + st("0.3.0") + vi(base) + vi(1286) + vi(1658)
                    + vi(4096) + vi(2048) + vi(0))
        elif kind == 17:
            h = b.by(); shapes = b.lst(lambda x: x.lst(lambda y: [y.f() for _ in range(6)]))
            def blk(x):
                name, first, cnt = x.st(), x.vi(), x.vi()
                props = x.lst(lambda p: (p.st(), p.lst(R.st)))
                x.vi(); x.f(); x.f(); x.u8(); x.u8(); x.u8(); x.u8()
                coll, outl, snd = x.vi(), x.vi(), x.st()
                x.f(); x.f(); x.f(); x.u8(); x.u8(); x.u8(); miss = x.u8()
                ss = [(x.vi(), x.vi()) for _ in range(x.vi())]
                return name, first, cnt, [p[0] for p in props], coll, outl, snd, miss, ss
            blocks = b.lst(blk)
            print("  BlockBinding hash", h.hex()[:16], "shapes", len(shapes))
            for bl in blocks:
                print("   ", bl[:8], "-> block id", 1286 + bl[1] - 35723)
                if bl[8]:
                    print("      state shapes: s0", shapes[bl[8][0][0]], "| s63", shapes[bl[8][-1][0]], "| distinct", len(set(bl[8])))
            payload("pumpkinslop:c2s", vi(17) + bytes([1]) + vi(len(h)) + h + st(""))
        elif kind == 18:
            items = b.lst(lambda x: (x.vi(), x.st(), x.i32(), x.lst(lambda c: (c.vi(), c.by()))))
            for it in items: print("   item", it[0], it[1], "state", it[2], "components", len(it[3]))
    elif pid == 15: send(7, r.rest())
    elif pid == 4: send(4, r.rest())
    elif pid == 5: send(5, r.rest())
    elif pid == 20: send(9)
    elif pid == 9: u = r.take(16); [send(6, u + vi(x)) for x in (3, 4, 0)]
    elif pid == 2: print(f"[{time.time()-t0:5.2f}s] CONFIG KICK", r.rest()[:300]); sys.exit(2)
    elif pid == 3: send(3); print(f"[{time.time()-t0:5.2f}s] PLAY: joined OK"); break
time.sleep(2); print("done")

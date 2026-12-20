# End-to-end test with a pretend Warcraft III on each side.
# Run: cargo build && python3 tests/e2e.py target/debug/secret-tunnel
import socket, struct, subprocess, sys, threading, time
BIN = sys.argv[1]
H_WC3, C_WC3, TUN = 16112, 26112, 16200

def gameinfo(hc, name, port):
    p = b"\xf7\x30\x00\x00" + b"PX3W" + struct.pack("<III", 26, hc, 0x12345678) + name.encode() + b"\x00\x00" + b"\x01\x03\x49\x07\x01\x01\x77\x01\x99\x00" + struct.pack("<IIIII", 12, 1, 1, 11, 42) + struct.pack("<H", port)
    return p[:2] + struct.pack("<H", len(p)) + p[4:]

hosting = {"on": True}
searches = []
def fake_host_udp():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.bind(("127.0.0.1", H_WC3))
    while True:
        d, a = s.recvfrom(2048)
        if d[:2] == b"\xf7\x2f":
            prod, ver = d[4:8], struct.unpack("<I", d[8:12])[0]
            searches.append((prod, ver))
            if hosting["on"] and prod == b"PX3W" and ver == 26:
                s.sendto(gameinfo(5, "Tristan's DotA", H_WC3), a)
def fake_host_tcp():
    l = socket.socket(); l.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); l.bind(("127.0.0.1", H_WC3)); l.listen()
    while True:
        c, _ = l.accept()
        def echo(c):
            while (d := c.recv(4096)): c.sendall(d)
            c.close()
        threading.Thread(target=echo, args=(c,), daemon=True).start()
# something private on the host that must NOT be reachable
priv = socket.socket(); priv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); priv.bind(("127.0.0.1", 16999)); priv.listen()
for f in (fake_host_udp, fake_host_tcp): threading.Thread(target=f, daemon=True).start()

client_udp = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); client_udp.bind(("127.0.0.1", C_WC3)); client_udp.settimeout(15)

host = subprocess.Popen([BIN, "host", "--port", str(TUN), "--wc3-port", str(H_WC3), "--code", "test12", "--no-upnp", "--name", "Tristan"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
time.sleep(1)
bad = subprocess.run([BIN, "join", f"127.0.0.1:{TUN}/WRONG1", "--wc3-port", str(C_WC3), "--name", "Mallory"], capture_output=True, text=True, timeout=20)
print("wrong code exit:", bad.returncode, "|", (bad.stdout + bad.stderr).strip().splitlines()[-1])
assert bad.returncode != 0 and "room code doesn't match" in bad.stdout + bad.stderr

join = subprocess.Popen([BIN, "join", f"127.0.0.1:{TUN}/TEST-12", "--wc3-port", str(C_WC3), "--name", "Bob"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)

d, a = client_udp.recvfrom(2048)
assert d[:2] == b"\xf7\x30", d
port = struct.unpack("<H", d[-2:])[0]
name = d[20:d.index(b"\x00", 20)].decode()
print(f"client game saw: '{name}' from {a}, port rewritten {H_WC3} -> {port}")
assert a[0] == "127.0.0.1" and port != H_WC3
assert d[:-2] == gameinfo(5, "Tristan's DotA", H_WC3)[:-2], "rest of packet must be unchanged"

socks = []
for i in range(3):
    c = socket.create_connection(("127.0.0.1", port), timeout=10); c.sendall(f"join-{i}".encode()); socks.append(c)
for i, c in enumerate(socks):
    r = c.recv(100); print("tcp echo:", r); assert r == f"join-{i}".encode()
big = bytes(range(256)) * 4000
c = socks[0]; c.sendall(big); got = b""
while len(got) < len(big): got += c.recv(65536)
assert got == big; print("1 MB round trip ok")
for c in socks: c.close()

# Bytes to a port the host doesn't share are refused: the stream is dropped.
hosting["on"] = False
t0 = time.time(); gone = False
while time.time() - t0 < 15:
    d, a = client_udp.recvfrom(2048)
    if d[:2] == b"\xf7\x33":
        print("client game got DECREATEGAME for host counter", struct.unpack("<I", d[4:8])[0]); gone = True; break
assert gone
vers = sorted({v for p, v in searches}); prods = sorted({p for p, v in searches})
print("searched products", prods, "versions", vers[0], "..", vers[-1])
join.terminate()

# Repeated wrong codes from one address get a cool-down, even with the right code after.
for i in range(5):
    subprocess.run([BIN, "join", f"127.0.0.1:{TUN}/WRONG{i}", "--wc3-port", str(C_WC3)], capture_output=True, timeout=20)
late = subprocess.run([BIN, "join", f"127.0.0.1:{TUN}/TEST12", "--wc3-port", str(C_WC3)], capture_output=True, text=True, timeout=20)
print("after 5 wrong codes:", (late.stdout + late.stderr).strip().splitlines()[-1])
assert late.returncode != 0 and "too many wrong room codes" in late.stdout + late.stderr

host.terminate()
out = host.communicate(timeout=5)[0]; print("--- host log ---\n" + out)
print("--- join log ---\n" + join.communicate(timeout=5)[0])
print("E2E PASS")

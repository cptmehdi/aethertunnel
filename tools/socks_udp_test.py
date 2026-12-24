import socket, struct, sys, os

PORT = 1819

def recv_exact(s, n):
    buf = b""
    while len(buf) < n:
        chunk = s.recv(n - len(buf))
        if not chunk:
            raise EOFError("closed")
        buf += chunk
    return buf

# Minimal DNS query for example.com A record
def dns_query():
    tid = 0x1234
    header = struct.pack(">HHHHHH", tid, 0x0100, 1, 0, 0, 0)
    qname = b"".join(bytes([len(p)]) + p.encode() for p in "example.com".split(".")) + b"\x00"
    return header + qname + struct.pack(">HH", 1, 1)

s = socket.create_connection(("127.0.0.1", PORT), timeout=8)
s.settimeout(8)
s.sendall(b"\x05\x01\x00")
print("greet", recv_exact(s, 2).hex())
s.sendall(b"\x05\x03\x00\x01\x00\x00\x00\x00\x00\x00")
head = recv_exact(s, 4)
print("reply", head.hex())
if head[1] != 0:
    print("UDP ASSOCIATE failed")
    sys.exit(1)
atyp = head[3]
if atyp == 1:
    addr = socket.inet_ntoa(recv_exact(s, 4))
    port = struct.unpack(">H", recv_exact(s, 2))[0]
elif atyp == 3:
    l = recv_exact(s, 1)[0]
    addr = recv_exact(s, l).decode()
    port = struct.unpack(">H", recv_exact(s, 2))[0]
else:
    addr = socket.inet_ntop(socket.AF_INET6, recv_exact(s, 16))
    port = struct.unpack(">H", recv_exact(s, 2))[0]
print("relay", addr, port)
if addr in ("0.0.0.0", "::"):
    addr = "127.0.0.1"
u = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
u.settimeout(6)
pkt = b"\x00\x00\x00\x01" + socket.inet_aton("1.1.1.1") + struct.pack(">H", 53) + dns_query()
u.sendto(pkt, (addr, port))
try:
    data, src = u.recvfrom(2048)
    print("udp reply", len(data), "from", src, data[:4].hex())
    # header 10 bytes: RSV(2) FRAG(1) ATYP(1) ADDR(4) PORT(2)
    if len(data) > 10 and data[3] == 1:
        dns = data[10:]
        print("dns id", dns[:2].hex(), "flags", dns[2:4].hex(), "ancount", struct.unpack(">H", dns[6:8])[0])
except socket.timeout:
    print("UDP timeout")
    sys.exit(2)

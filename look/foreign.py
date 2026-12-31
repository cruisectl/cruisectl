"""Plays another computer: a TCP client behind an interface of its own. Needs root."""
import fcntl, os, random, select, socket, struct, subprocess, sys, time
ME, OTHER = "10.99.7.1", "10.99.7.2"
port = int(sys.argv[1])
mac = sys.platform == "darwin"
if mac:
    s = socket.socket(32, socket.SOCK_DGRAM, 2)
    info = fcntl.ioctl(s, 0xC0644E03, struct.pack("I96s", 0, b"com.apple.net.utun_control"))
    s.connect((struct.unpack("I96s", info)[0], 0))
    name = s.getsockopt(2, 2, 20).rstrip(b"\0").decode()
    subprocess.run(["/sbin/ifconfig", name, ME, OTHER, "up"], check=True)
    fd, head = s.fileno(), struct.pack(">I", 2)
else:
    fd = os.open("/dev/net/tun", os.O_RDWR)
    fcntl.ioctl(fd, 0x400454CA, struct.pack("16sH", b"look0", 1))
    c = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    for op, ip in [(0x8916, ME), (0x8918, OTHER)]:
        fcntl.ioctl(c, op, struct.pack("16sHH4s8x", b"look0", 2, 0, socket.inet_aton(ip)))
    fcntl.ioctl(c, 0x8914, struct.pack("16sH", b"look0", 0x41 | 0x10))
    head = struct.pack(">HH", 0, 0x800)
time.sleep(0.3)
a, b = socket.inet_aton(OTHER), socket.inet_aton(ME)
def total(data):
    data += b"\0" * (len(data) % 2)
    n = sum(struct.unpack(">%dH" % (len(data) // 2), data))
    while n >> 16: n = (n & 0xFFFF) + (n >> 16)
    return ~n & 0xFFFF
mine = random.randint(20000, 60000)
def send(seq, ack, flags):
    t = struct.pack(">HHIIBBHHH", mine, port, seq, ack, 0x50, flags, 65535, 0, 0)
    c = total(a + b + struct.pack(">BBH", 0, 6, len(t)) + t)
    t = t[:16] + struct.pack(">H", c) + t[18:]
    i = struct.pack(">BBHHHBBH4s4s", 0x45, 0, 40, 1, 0, 64, 6, 0, a, b)
    i = i[:10] + struct.pack(">H", total(i)) + i[12:]
    os.write(fd, head + i + t)
send(1000, 0, 2)
end, state, last = time.time() + 4, "silent", time.time()
while time.time() < end:
    if not select.select([fd], [], [], 0.5)[0]:
        if state == "silent" and time.time() - last > 1: send(1000, 0, 2); last = time.time()
        continue
    p = os.read(fd, 4096)[4:]
    if p[0] >> 4 != 4 or p[9] != 6: continue
    h = (p[0] & 15) * 4
    t = p[h:struct.unpack(">H", p[2:4])[0]]
    if struct.unpack(">H", t[2:4])[0] != mine: continue
    seq, flags, body = struct.unpack(">I", t[4:8])[0], t[13], t[(t[12] >> 4) * 4:]
    if flags & 4: state += "+reset"; break
    if flags & 18 == 18: state = "handshake"; send(1001, seq + 1, 16)
    if body: state = "READ " + body.decode().strip(); break
print(state)

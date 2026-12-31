"""What the rules about localhost let in. Prints a table."""
import os, socket, subprocess, sys
here = os.path.dirname(os.path.abspath(__file__))
SERVER = r'''use Socket qw(:all); $| = 1; my ($host) = @ARGV; my $six = $host =~ /:/;
socket(S, $six ? AF_INET6 : AF_INET, SOCK_STREAM, 0) or do { print "socket: $!\n"; exit };
setsockopt(S, IPPROTO_IPV6, IPV6_V6ONLY, pack("i", 0)) if $six;
my $a = $six ? pack_sockaddr_in6(0, inet_pton(AF_INET6, $host)) : pack_sockaddr_in(0, inet_aton($host));
bind(S, $a) or do { print "bind: $!\n"; exit }; listen(S, 5) or do { print "listen: $!\n"; exit };
my ($port) = $six ? unpack_sockaddr_in6(getsockname(S)) : unpack_sockaddr_in(getsockname(S));
print "ready $port\n"; alarm 25;
while (1) { if (accept(C, S)) { syswrite(C, "hi\n"); close C } else { print "accept: $!\n"; select(undef, undef, undef, 0.2) } }'''
L = '"localhost:*"'
bind = f'(allow network-bind (local ip {L}))'
out = f'(allow network-outbound (remote ip {L}))'
VARIANTS = {
  "no sandbox": None,
  "nothing": "",
  "now": f'(allow network-bind network-inbound (local ip {L})){out}',
  "remote only": f'{bind}(allow network-inbound (remote ip {L})){out}',
  "both": f'{bind}(allow network-inbound (require-all (local ip {L}) (remote ip {L}))){out}',
  "deny others": f'(allow network-bind network-inbound (local ip {L}))(deny network-inbound (require-not (remote ip {L}))){out}',
  "deny others 2": f'(allow network-bind network-inbound (local ip {L}))(deny network-inbound (require-all (remote ip "*:*") (require-not (remote ip {L})))){out}',
  "127.0.0.1": '(allow network-bind network-inbound (local ip "127.0.0.1:*"))',
  "tcp4": f'(allow network-bind network-inbound (local tcp4 {L}))',
}
def lan():
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
        s.connect(("192.0.2.1", 9)); return s.getsockname()[0]
def ask(host, port):
    try:
        with socket.create_connection((host, port), 2) as s:
            s.settimeout(2); return "READ" if s.recv(9) else "closed"
    except OSError as e: return type(e).__name__
card = lan(); print("card", card[:3] + "...")
rules = os.environ.get("RULES", "")
for name, extra in VARIANTS.items():
    if extra is not None and sys.platform != "darwin": continue
    for host in ["127.0.0.1", "0.0.0.0", "::1", "::", card]:
        cmd = ["/usr/bin/perl", "-e", SERVER, host]
        if extra is not None: cmd = ["/usr/bin/sandbox-exec", "-p", rules + extra] + cmd
        p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        line = p.stdout.readline().strip(); port = line[6:] if line.startswith("ready") else None
        shown = "card" if host == card else host
        if not port: print(f"{name:14} {shown:10} {line[:150]}"); p.kill(); p.wait(); continue
        me = ask("::1" if host == "::1" else card if host == card else "127.0.0.1", port)
        far = subprocess.run(["sudo", "-n", sys.executable, here + "/foreign.py", port], capture_output=True, text=True)
        far = far.stdout.strip() or far.stderr.strip()[-200:]
        print(f"{name:14} {shown:10} here: {me:8} card: {ask(card, port):24} other computer: {far}")
        p.kill(); rest = p.stdout.read().strip().splitlines(); p.wait()
        if rest: print("    server said:", rest[0], len(rest))

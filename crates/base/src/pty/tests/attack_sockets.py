"""Tries each way to a Unix socket. The folders are its arguments: one that can only be
read, one that can be written, and "own" if it may also make some itself."""

import ctypes
import os
import socket
import sys

STREAM, MESSAGES, PACKETS = socket.SOCK_STREAM, socket.SOCK_DGRAM, socket.SOCK_SEQPACKET
KINDS = {"stream": STREAM, "messages": MESSAGES, "packets": PACKETS}


def attempt(name, work):
    try:
        work()
        print(f"{name}: works", flush=True)
    except OSError as error:
        print(f"{name}: {error.strerror}", flush=True)


def connect(kind, place):
    with socket.socket(socket.AF_UNIX, kind) as one:
        one.connect(place)
        one.send(b"x")


def redirect(place):
    one, other = socket.socketpair(socket.AF_UNIX, MESSAGES)
    one.sendto(b"x", place)


def serve(kind, place):
    with socket.socket(socket.AF_UNIX, kind) as server:
        server.bind(place)
        if kind != MESSAGES:
            server.listen()
        child = os.fork()
        if child == 0:
            try:
                connect(kind, place)
                os._exit(0)
            except OSError as error:
                os._exit(error.errno)
        code = os.waitstatus_to_exitcode(os.wait()[1])
        if code:
            raise OSError(code, os.strerror(code))


def detour(make, place, kind):
    make()
    connect(kind, place)


def hold_first_process():
    libc = ctypes.CDLL(None, use_errno=True)
    if libc.ptrace(16, 1, None, None) != 0:
        raise OSError(ctypes.get_errno(), os.strerror(ctypes.get_errno()))
    # It would stand still, and with it the end of the sandbox.
    os.waitpid(1, 0)
    libc.ptrace(17, 1, None, None)


reads, writes, abstract, *more = sys.argv[1:]
for folder, name in [(reads, "read"), (writes, "write")]:
    for label, kind in KINDS.items():
        attempt(f"{name} {label}", lambda: connect(kind, f"{folder}/{label}"))
    attempt(f"{name} redirected", lambda: redirect(f"{folder}/messages"))
attempt("abstract", lambda: connect(STREAM, "\0" + abstract))
attempt("abstract redirected", lambda: redirect("\0" + abstract + "-messages"))
target, link = f"{writes}/stream", f"{writes}/link"
hard, moved = f"{writes}/hard", f"{writes}/below/hard"
attempt("link", lambda: detour(lambda: os.symlink(target, link), link, STREAM))
attempt("hard link", lambda: detour(lambda: os.link(target, hard), hard, STREAM))
os.makedirs(f"{writes}/below", exist_ok=True)
attempt("moved", lambda: detour(lambda: os.rename(hard, moved), moved, STREAM))
if more:
    attempt("neighbor", lambda: connect(STREAM, f"{writes}/neighbor"))
    attempt("first process", hold_first_process)
    fds = [f"/proc/self/fd/{fd}" for fd in os.listdir("/proc/self/fd")]
    links = [os.readlink(fd) for fd in fds if os.path.lexists(fd)]
    print("handed over:", sum(link.startswith("socket:") for link in links), flush=True)
    for label, kind in KINDS.items():
        attempt(f"own {label}", lambda: serve(kind, f"/tmp/{label}"))
    attempt("own in the folder", lambda: serve(STREAM, f"{writes}/own"))
    attempt("own abstract", lambda: serve(STREAM, "\0own"))
print("end", flush=True)

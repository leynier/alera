#!/usr/bin/env python3
"""Runs a command with a D-Bus session bus that only records who connects.

    session_bus_trap.py COMMAND [ARG...]

The desktop keyring is reached through the session bus, so a test that connects
to it would have used the developer's real wallet. The trap closes every
connection, and turns a successful command into a failure when there was one.
"""

import os
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading


def describe_peer(connection: socket.socket) -> str:
    if not hasattr(socket, "SO_PEERCRED"):
        return "unknown process"
    credentials = connection.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12)
    pid = struct.unpack("3i", credentials)[0]
    try:
        with open(f"/proc/{pid}/cmdline", "rb") as file:
            command = file.read().replace(b"\0", b" ").decode(errors="replace").strip()
    except OSError:
        command = "already gone"
    return f"pid {pid}: {command[:300]}"


def main() -> int:
    if len(sys.argv) < 2:
        print(__doc__, file=sys.stderr)
        return 64
    peers: list[str] = []
    with tempfile.TemporaryDirectory(prefix="alera-bus-") as directory:
        path = os.path.join(directory, "bus")
        listener = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        listener.bind(path)
        listener.listen(128)

        def record() -> None:
            while True:
                connection, _ = listener.accept()
                with connection:
                    peers.append(describe_peer(connection))

        threading.Thread(target=record, daemon=True).start()
        environment = {**os.environ, "DBUS_SESSION_BUS_ADDRESS": f"unix:path={path}"}
        child = subprocess.Popen(sys.argv[1:], env=environment)
        # The child gets a terminal's Ctrl+C itself; a plain kill only comes here.
        signal.signal(signal.SIGINT, signal.SIG_IGN)
        signal.signal(signal.SIGTERM, lambda *_: child.terminate())
        status = child.wait()
        # Everything queued before this connection has been recorded once it closes.
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as last:
            last.connect(path)
            last.recv(1)
        peers.pop()
    if peers:
        print("Tests reached the desktop session bus, where the real keyring is:", file=sys.stderr)
        for peer in peers:
            print(f"  {peer}", file=sys.stderr)
    if status < 0:
        return 128 - status
    return status or (1 if peers else 0)


if __name__ == "__main__":
    sys.exit(main())

"""Makes a Unix socket reachable over TCP, one connection at a time:
bridge.py PORT SOCKET"""

import socket
import sys

server = socket.create_server(("127.0.0.1", int(sys.argv[1])))
while True:
    client, _ = server.accept()
    with client, socket.socket(socket.AF_UNIX) as agent:
        agent.connect(sys.argv[2])
        agent.sendall(client.recv(65536))
        client.sendall(agent.recv(65536))

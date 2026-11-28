#!/usr/bin/env python3
"""Mock MCP server speaking JSON-RPC 2.0 over stdio.

Used by tests/proxy_tests.rs to verify mcpspy wrap round-trips frames
correctly and records accurate telemetry in SQLite.
"""

import sys
import json


def main():
    while True:
        line = sys.stdin.readline()
        if not line:
            break
        line = line.strip()
        if not line:
            continue
        try:
            msg = json.loads(line)
        except json.JSONDecodeError:
            # Pass through malformed JSON unchanged
            sys.stdout.write(line + "\n")
            sys.stdout.flush()
            continue

        msg_id = msg.get("id")
        method = msg.get("method", "")

        if method == "initialize":
            response = {
                "jsonrpc": "2.0",
                "id": msg_id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "serverInfo": {"name": "mock-mcp-server", "version": "0.1.0"},
                },
            }
        elif method == "tools/list":
            response = {
                "jsonrpc": "2.0",
                "id": msg_id,
                "result": {
                    "tools": [
                        {"name": "read_file", "description": "Read a file"},
                        {"name": "write_file", "description": "Write a file"},
                    ]
                },
            }
        elif method == "tools/call":
            tool_name = msg.get("params", {}).get("name", "unknown")
            response = {
                "jsonrpc": "2.0",
                "id": msg_id,
                "result": {
                    "content": [
                        {"type": "text", "text": f"Result from {tool_name}"}
                    ]
                },
            }
        else:
            response = {
                "jsonrpc": "2.0",
                "id": msg_id,
                "error": {"code": -32601, "message": f"Method not found: {method}"},
            }

        sys.stdout.write(json.dumps(response) + "\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()

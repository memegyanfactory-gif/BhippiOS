"""A stub stdio MCP server for measuring what Bhippi's tool list costs
(docs/token-audit.md, harness plan H4.8). It serves the tools and server
instructions of a JSON dump written by
`BHIPPI_DUMP_TOOLS=<dir> cargo test -p bhippi-game --test tool_budget`
and answers nothing else.

    python -I stub_mcp.py <dump.json>
"""
import json
import sys

dump = json.load(open(sys.argv[1], encoding="utf-8"))


def reply(id_, result):
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": id_, "result": result}) + "\n")
    sys.stdout.flush()


for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method, id_ = msg.get("method"), msg.get("id")
    if id_ is None:
        continue
    if method == "initialize":
        reply(id_, {
            "protocolVersion": msg.get("params", {}).get("protocolVersion", "2025-06-18"),
            "capabilities": {"tools": {"listChanged": False}},
            "serverInfo": {"name": "bhippi", "version": "stub"},
            "instructions": dump.get("instructions", ""),
        })
    elif method == "tools/list":
        reply(id_, {"tools": dump["tools"]})
    elif method == "tools/call":
        reply(id_, {"content": [{"type": "text", "text": "stub"}], "isError": False})
    else:
        reply(id_, {})

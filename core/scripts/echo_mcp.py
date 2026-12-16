"""Tiny stdio MCP server for testing aicore's MCP client. Tools: `reverse` (read-only), `add`."""
import json
import sys

TOOLS = [
    {"name": "reverse", "description": "Reverse a string.",
     "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]},
     "annotations": {"readOnlyHint": True}},
    {"name": "add", "description": "Add two numbers.",
     "inputSchema": {"type": "object", "properties": {"a": {"type": "number"}, "b": {"type": "number"}}, "required": ["a", "b"]}},
]

def reply(id_, result=None, error=None):
    msg = {"jsonrpc": "2.0", "id": id_}
    msg["error" if error else "result"] = error or result
    sys.stdout.write(json.dumps(msg) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    req = json.loads(line)
    method, id_ = req.get("method"), req.get("id")
    if id_ is None:
        continue  # notification
    if method == "initialize":
        reply(id_, {"protocolVersion": req["params"]["protocolVersion"], "capabilities": {"tools": {}},
                    "serverInfo": {"name": "echo-mcp", "version": "0.1"}})
    elif method == "tools/list":
        reply(id_, {"tools": TOOLS})
    elif method == "tools/call":
        name, args = req["params"]["name"], req["params"].get("arguments", {})
        if name == "reverse":
            reply(id_, {"content": [{"type": "text", "text": args["text"][::-1]}]})
        elif name == "add":
            reply(id_, {"content": [{"type": "text", "text": str(args["a"] + args["b"])}]})
        else:
            reply(id_, {"content": [{"type": "text", "text": f"unknown tool {name}"}], "isError": True})
    else:
        reply(id_, error={"code": -32601, "message": "method not found"})

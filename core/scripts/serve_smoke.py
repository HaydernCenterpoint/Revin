"""Drive `aicore serve` over NDJSON. Denies every permission request (no shell runs).

usage: python -I serve_smoke.py <aicore.exe> <workspace> <model> [extra aicore args...]
"""
import json
import subprocess
import sys

exe, workspace, model, *extra = sys.argv[1:]
proc = subprocess.Popen(
    [exe, "--model", model, "--workspace", workspace, "--mode", "accept-edits", *extra, "serve"],
    stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8", bufsize=1,
)

def send(msg):
    proc.stdin.write(json.dumps(msg) + "\n")
    proc.stdin.flush()

prompt = (
    "List the workspace, read notes.txt, then create summary.md containing only the number of lines "
    "in notes.txt. Finally try to run the command `type summary.md` and report what happened."
)
text, counts = [], {}
for line in proc.stdout:
    ev = json.loads(line)
    kind = ev["type"]
    counts[kind] = counts.get(kind, 0) + 1
    if kind == "ready":
        print(f"READY session={ev['session_id']} provider={ev['provider']} mode={ev['mode']} tools={len(ev['tools'])}")
        if counts[kind] == 1:
            send({"type": "user", "text": prompt})
    elif kind == "text_delta":
        text.append(ev["text"])
    elif kind == "tool_call":
        print(f"TOOL_CALL {ev['name']} {json.dumps(ev['input'])[:120]}")
    elif kind == "permission_request":
        print(f"PERMISSION_REQUEST {ev['tool']} risk={ev['risk']} -> deny")
        send({"type": "permission_response", "id": ev["id"], "decision": "deny", "reason": "smoke test denies commands"})
    elif kind == "tool_result":
        print(f"TOOL_RESULT {ev['name']} error={ev['is_error']} {ev['content'][:80]!r}")
    elif kind == "error":
        print("ERROR", ev["message"])
    elif kind == "turn_complete":
        print("ASSISTANT:", "".join(text).strip())
        print(f"TURN_COMPLETE stop={ev['stop_reason']} calls={ev['model_calls']} usage={ev['usage']}")
        send({"type": "shutdown"})
proc.wait(timeout=30)
print("exit", proc.returncode, "event counts", counts)

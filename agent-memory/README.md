# agent-memory

Shared memory of parts you have already built, for every coding agent on this computer. Written in [Blood](https://github.com/anomalyco/blood).

An agent asks it before building something new. If an earlier project already has that part, the agent tells you where it is and asks. If you agree, it takes the saved files, adapts them and records how it went.

| MCP tool | What it does |
|---|---|
| `find_part` | Finds parts that fit a task, in English or Vietnamese |
| `read_part` | Returns the files, only with `user_agreed: true` |
| `save_part` | Saves a part with copies of its files |
| `report_reuse` | Records whether a reuse worked, which changes the ranking |
| `resume_work` | The open goals of a project, and where earlier agents stopped |
| `hand_off` | Leaves a note for the next agent |
| `set_goal`, `reach_goal` | What the user wants to reach in a project |

Start it with `agent-memory.exe serve`. The commands `list`, `find`, `show`, `work` and `forget` are for you.

Parts are plain, unencrypted files in `.agent-memory` in your home folder. Set `AGENT_MEMORY_DIR` to keep them elsewhere. Files that look like they hold passwords or keys are refused, but the check can miss some.

`user_agreed` is the agent's word. The program can't check that you really said yes.

Build with `./build.sh` in Git Bash.

## Leaders

`agent-memory.exe lead FOLDER` gives an agent the tools to lead a team: projects, work, questions for the user, goals, and pages with its rules and plan. `answer FOLDER` is the read-only version for a leader that answers another one. Both work on files in `FOLDER`. Revin runs the sessions.

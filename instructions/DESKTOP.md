## Desktop-specific instructions

Use this server to launch local processes and to read or modify regular files on the host machine. File access and process execution are not sandboxed; they use the operating-system permissions of the account running the server. Confirm paths and targets before performing destructive operations.

### Desktop process and file behaviour

- The default working directory and relative-file base are the host temporary directory.
- For bounded foreground execution, provide both `timeout_ms` and `timeout_action`. With `detached = true`, `timeout_action = "detach"` is redundant, so the server ignores both timeout fields and launches detached normally. A detached `timeout_action = "stop"` remains meaningful and stops the process after `timeout_ms` if it is still running.
- The server may be configured with a Maximum request timeout for all tool calls. For foreground launches it cooperatively shortens an omitted or overly long process timeout so process cleanup can finish before that request deadline. If no process timeout/action was supplied, reaching this server limit detaches the process by default so it can continue running. Use detached execution deliberately when work is expected to outlive the request limit.
- A foreground launch that reaches either its own process timeout or the server request limit is returned with `isError = true`; both timeout causes use the same `Outcome:` wording to report whether the process was detached, stopped, or could not be confirmed stopped.
- Server-generated Maximum request timeout errors name the tool and include an `Outcome:` sentence describing whether work was cancelled, detached/still running, stopped, or may still be completing in blocking filesystem code.
- A stop timeout terminates only the immediate child process; descendant processes may continue running.
- `read_binary_file` has a hard server limit of 100,000,000 bytes (100 MB).

## Task-specific instructions

- Further instructions can be found in `${INSTRUCTIONS_DIR}` on the host machine. Use `read_file` with an absolute path to read the relevant file.
- For software development tasks, read and follow `SOFTWARE_DEV.md` in that directory.

# Codex CLI 0.177.1 measurement and operator setup

On 2026-12-23, Codex CLI 0.177.1 was run in an isolated 120×40 PTY with
`--ask-for-approval on-request --sandbox read-only`. The prompt requested one
`touch` command in a scratch directory. Codex emitted native OSC 7501
`idle`, `working`, then `blocked:permission` before displaying the complete
shell permission picker. The shell command was not approved or executed. A separate no-tool turn
reported `idle`, `working`, then `done`, confirming the routine end state. The
terminal capture was rendered to a screen and its scratch path was normalized;
see [`03-permission-dialog.screen.txt`](../tests/fixtures/codex-0.177.1/03-permission-dialog.screen.txt)
and the adjacent metadata file. This is a measured screen, not a full holder
replay recording. The full replay set and Claude support remain open in #93.

Set a launch profile with `agent: "codex"`, normal permission mode, and a
measured Codex CLI version. The profile may use `--ask-for-approval on-request`
and `--sandbox read-only`. `send_input` requires `idle` or `done` status;
`answer_dialog` requires `blocked` with the matching kind and a complete
picker. The measured shell picker supports `allow_once` and `deny_once`.
Codex folder access, edit and grant pickers are never confirmed through MCP;
the operator answers those directly at the terminal. Update `deny_once` maps
to the visible Skip option; its status kind has not yet been measured live.

The flag guard rejects Codex approval and sandbox bypasses, config and profile
overrides, `--add-dir`, feature toggles, and `--search`. `-C` and `--cd` are
allowed; they change Codex's working directory after the profile's initial
`cwd` check. Shell expansion syntax (`$`, backticks, and backslashes) is refused
for Codex starts. The server does not inspect the default Codex config
or environment variables. Run the [dialog canary](operator-e2e/dialog-canary.md)
when changing the CLI version or integration.

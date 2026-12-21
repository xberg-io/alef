"""Run the ignored locked-handle host tests and fail unless every selected one executed."""

import os
import re
import shutil
import subprocess
import sys

NODE_AND_WASM = (
    "node_locked_handles_neither_block_the_event_loop_nor_deadlock",
    "wasm_locked_handles_neither_trap_nor_deadlock",
)
RUBY = "ruby_synchronous_methods_raise_while_an_async_call_holds_the_handle"


def expected_tests(platform):
    # RubyInstaller is a MinGW build, which the MSVC host toolchain cannot link an extension against.
    return NODE_AND_WASM if platform == "win32" else (*NODE_AND_WASM, RUBY)


def all_executed(log, expected):
    summaries = re.findall(r"^test result: .*$", log, re.MULTILINE)
    healthy = f"test result: ok. {len(expected)} passed; 0 failed; 0 ignored;"
    return len(summaries) == 1 and summaries[0].startswith(healthy)


def main():
    expected = expected_tests(sys.platform)
    mise = shutil.which("mise")
    if mise is None:
        raise SystemExit("mise is not on PATH")
    command = [mise, "run", "test:run", "--", "--test", "locked_handle_native", "--"]
    command += ["--ignored", "--exact", "--test-threads=1", *expected]
    environment = {**os.environ, "MISE_TASK_OUTPUT": "interleave"}
    lines = []
    with subprocess.Popen(
        command,
        env=environment,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        encoding="utf-8",
        errors="replace",
    ) as process:
        for line in process.stdout:
            print(line, end="", flush=True)
            lines.append(line)
    if process.returncode != 0:
        raise SystemExit(process.returncode)
    if not all_executed("".join(lines), expected):
        raise SystemExit(f"locked-handle gate expected {len(expected)} executed tests with none ignored")
    print(f"locked-handle gate verified {len(expected)} executed tests")


if __name__ == "__main__":
    main()

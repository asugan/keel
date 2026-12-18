# /// script
# requires-python = ">=3.11"
# dependencies = ["mcp==1.26.0", "pydantic-settings==2.12.0"]
# ///
"""Optional stdio adapter. Run in a trusted game root with keel on PATH."""

import re
import subprocess
from pathlib import Path

from mcp.server.fastmcp import FastMCP

server = FastMCP("keel", log_level="WARNING")


def run(*args: str) -> str:
    result = subprocess.run(
        ["keel", *args],
        check=False,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        timeout=10,
    )
    if result.returncode:
        raise ValueError(
            result.stderr.strip()
            or result.stdout.strip()
            or f"exit {result.returncode}"
        )
    return result.stdout


def local_report(name: str) -> str:
    path = Path(name).resolve(strict=True)
    if not path.is_relative_to(Path.cwd()) or not path.is_file():
        raise ValueError("Expected a report inside the game root")
    return str(path)


@server.tool(structured_output=False)
def context(term: str | None = None) -> str:
    """Map game files or find literal matches."""
    return run("context") if term is None else run("context", term)


@server.tool(structured_output=False)
def inspect(report: str, fields: str | None = None, since: str | None = None) -> str:
    """Summarize a game report. Optional comma-separated fields and earlier report."""
    args = ["inspect", local_report(report)]
    if fields is not None:
        args.extend(["--fields", fields])
    if since is not None:
        args.extend(["--since", local_report(since)])
    return run(*args)


@server.tool(structured_output=False)
def diagnose(code: str) -> str:
    """Explain a Keel error code and next step."""
    if not re.fullmatch(r"E[0-9]{3}", code):
        raise ValueError("Expected E followed by three digits")
    return run("diagnose", code)


if __name__ == "__main__":
    server.run()

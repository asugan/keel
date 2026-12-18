# /// script
# requires-python = ">=3.11"
# dependencies = ["mcp==1.26.0", "pydantic-settings==2.12.0", "tiktoken==0.14.0"]
# ///
"""Replay a fixed discovery and debugging transcript, not a model session."""

import asyncio
import json
import os
import shlex
import subprocess
import sys
from pathlib import Path
from xml.sax.saxutils import escape

import tiktoken
from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

HERE = Path(__file__).resolve().parent
ENC = tiktoken.get_encoding("o200k_base")


def tokens(text):
    return len(ENC.encode_ordinary(text))


def payload(value):
    return tokens(json.dumps(value, separators=(",", ":"), ensure_ascii=False))


def call(name, **arguments):
    return payload({"name": name, "arguments": arguments})


def skill_cost():
    path = HERE / "keel/SKILL.md"
    text = path.read_text()
    meta = dict(
        line.split(": ", 1) for line in text.split("---", 2)[1].strip().splitlines()
    )
    entry = f"""  <skill>
    <name>{escape(meta["name"])}</name>
    <description>{escape(meta["description"])}</description>
    <location>{escape(str(path))}</location>
  </skill>"""
    return tokens(entry), call("read", path=str(path)), tokens(text)


async def compare(session, term, fields):
    await session.initialize()
    tools = (await session.list_tools()).tools
    prefix = "mcp__keel__"
    schemas = payload(
        [
            {
                "name": prefix + t.name,
                "description": t.description,
                "parameters": t.inputSchema,
            }
            for t in tools
        ]
    )
    cli = direct = replies = 0
    cases = [
        ("context", [], {}),
        ("context", [term], {"term": term}),
        ("inspect", ["after.json"], {"report": "after.json"}),
        (
            "inspect",
            ["after.json", "--fields", fields, "--since", "before.json"],
            {"report": "after.json", "fields": fields, "since": "before.json"},
        ),
        ("diagnose", ["E402"], {"code": "E402"}),
    ]
    for name, args, params in cases:
        command = ["keel", name, *args]
        expected = await asyncio.to_thread(
            subprocess.check_output, command, text=True, timeout=10
        )
        result = await session.call_tool(name, params)
        if (
            result.isError
            or len(result.content) != 1
            or result.content[0].text != expected
        ):
            raise RuntimeError(f"Mismatch: {command}: {result.content}")
        cli += call("bash", command=shlex.join(command))
        direct += call(prefix + name, **params)
        replies += tokens(expected)
    for name, params in [
        ("inspect", {"report": "/dev/null"}),
        ("diagnose", {"code": "-"}),
        ("diagnose", {"code": "E999"}),
    ]:
        if not (await session.call_tool(name, params)).isError:
            raise RuntimeError(f"Expected tool error: {name} {params}")
    entry, read, body = skill_cost()
    print(
        json.dumps(
            {
                "matched": len(cases),
                "replies": replies,
                "bash_calls": cli,
                "mcp_calls": direct,
                "schemas": schemas,
                "skill_entry": entry,
                "skill_read": read,
                "instructions": body,
                "cli": cli + replies,
                "mcp": schemas + direct + replies,
                "skill": entry + read + body + cli + replies,
            }
        )
    )


async def main(term, fields):
    server = StdioServerParameters(
        command=sys.executable,
        args=[str(HERE / "server.py")],
        env={"PATH": os.environ["PATH"]},
    )
    async with stdio_client(server) as streams, ClientSession(*streams) as session:
        await compare(session, term, fields)


if __name__ == "__main__":
    asyncio.run(main(*sys.argv[1:]))

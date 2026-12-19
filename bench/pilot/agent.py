#!/usr/bin/env python3
"""Linux x86_64 pilot: restrict Pi and descendants to game, tools and session.

Use the Landlock v2 filesystem ABI. This is fixture isolation, not a security
boundary for untrusted code (network, metadata and other IPC aren't filtered).
"""
import ctypes as c
import os
from pathlib import Path
import platform
import sys
import tempfile

if platform.machine() != 'x86_64' or sys.platform != 'linux':
    raise SystemExit('pilot requires Linux x86_64')
libc = c.CDLL(None, use_errno=True)


def checked(rc):
    if rc < 0:
        raise OSError(c.get_errno(), os.strerror(c.get_errno()))
    return rc


# landlock_create_ruleset, landlock_add_rule, landlock_restrict_self
rights = c.c_uint64((1 << 14) - 1)  # include REFER for Cargo's atomic renames
read = 1 | 4 | 8  # execute, read file, list directory
rules = checked(libc.syscall(444, c.byref(rights), c.sizeof(rights), 0))


class PathRule(c.Structure):
    _pack_ = 1
    _fields_ = [('access', c.c_uint64), ('fd', c.c_int)]


def allow(path, access=read):
    fd = os.open(path, os.O_PATH | os.O_CLOEXEC)
    try:
        rule = PathRule(access if Path(path).is_dir() else access & 7, fd)
        checked(libc.syscall(445, rules, 1, c.byref(rule), 0))
    finally:
        os.close(fd)


home = Path.home()
work = Path.cwd()
session = Path(sys.argv[sys.argv.index('--session-dir') + 1])
session.mkdir(parents=True, exist_ok=True)
tmp = Path(tempfile.mkdtemp(prefix='pilot-tools-', dir='/tmp'))
allow(tmp, rights.value)
os.environ['TMPDIR'] = str(tmp)
os.environ.pop('OLDPWD', None)
for path in ['/usr', '/etc', '/opt', '/sys', '/proc', '/var', '/run', home/'.nvm', home/'.rustup', home/'.local/share/pi-node']:
    if Path(path).exists():
        allow(path)
for path in [work, session, '/dev', home/'.cargo', home/'.npm', home/'.pi/agent/bin', home/'.pi/agent/install']:
    allow(path, rights.value)
# No global packages, skill configuration, prior session history or trust list.
config = Path(tempfile.mkdtemp(prefix='pilot-pi-', dir='/tmp'))
allow(config, rights.value)
# Pi takes a directory lock at the resolved auth path.
allow(home/'.pi/agent', (1 << 4) | (1 << 7))
os.environ['PI_CODING_AGENT_DIR'] = str(config)
for name in ['AGENTS.md', 'models.json', 'auth.json']:
    original = home/'.pi/agent'/name
    # Pi persists OAuth refreshes in place. Grant WRITE_FILE only on that
    # existing file, not creation, replacement or writes to other settings.
    allow(original, read | 2 if name == 'auth.json' else read)
    if not (config/name).exists():
        (config/name).symlink_to(original)
if (work/'Cargo.toml').exists():
    engine = Path(str(work) + '-keel')
    for name in ['Cargo.toml', 'Cargo.lock', 'crates', 'docs/api.md', 'docs/diagnostics.md', 'rust-toolchain.toml']:
        allow(engine / name)
    allow(str(work) + '-bin')
checked(libc.prctl(38, 1, 0, 0, 0))  # PR_SET_NO_NEW_PRIVS
checked(libc.syscall(446, rules, 0))
os.close(rules)
os.execvp('pi', ['pi', *sys.argv[1:]])

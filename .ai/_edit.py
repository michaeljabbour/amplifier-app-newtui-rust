"""Tiny precise in-place editor for this HGT slice (worktree writes only)."""
from __future__ import annotations
import sys, pathlib

def replace(path: str, old: str, new: str, *, count: int = 1) -> None:
    p = pathlib.Path(path)
    s = p.read_text()
    n = s.count(old)
    if n == 0:
        raise SystemExit(f"NOT FOUND in {path}:\n---\n{old}\n---")
    if count == 1 and n != 1:
        raise SystemExit(f"NOT UNIQUE ({n}x) in {path}:\n---\n{old}\n---")
    p.write_text(s.replace(old, new, count))
    print(f"edited {path} ({n if count!=1 else 1} occ)")

def insert_after(path: str, anchor: str, block: str) -> None:
    p = pathlib.Path(path)
    s = p.read_text()
    if s.count(anchor) != 1:
        raise SystemExit(f"anchor not unique/found ({s.count(anchor)}x) in {path}")
    s = s.replace(anchor, anchor + block, 1)
    p.write_text(s)
    print(f"inserted into {path}")

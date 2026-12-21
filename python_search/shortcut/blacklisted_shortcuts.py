"""
Shortcuts that must never be bound, with the reason. Binding or running one raises BlacklistedShortcutError.
"""

from __future__ import annotations

BLACKLISTED_SHORTCUTS = {
    "⌘R": "conflicts with browser reload",
}


class BlacklistedShortcutError(Exception):
    pass


def _canonical(shortcut: str) -> str:
    return "".join(sorted("".join(str(shortcut).split()).lower()))


_BLACKLIST_BY_CANONICAL = {
    _canonical(shortcut): (shortcut, reason) for shortcut, reason in BLACKLISTED_SHORTCUTS.items()
}


def assert_not_blacklisted(shortcut: str, entry_key: str = "") -> None:
    match = _BLACKLIST_BY_CANONICAL.get(_canonical(shortcut))
    if match:
        blacklisted, reason = match
        where = f" (entry {entry_key!r})" if entry_key else ""
        raise BlacklistedShortcutError(f"Shortcut {shortcut!r}{where} is blacklisted as {blacklisted!r}: {reason}")

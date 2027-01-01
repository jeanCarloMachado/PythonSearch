import pytest

from python_search.shortcut.shortcuts import LINUX, MAC, entry_shortcuts, keyd_remap, to_linux_accelerator


def test_entry_shortcuts_reads_both_fields():
    content = {"shortcut": "⌥C", "shortcuts": ["⌘⇧M", "⌥M"]}

    assert entry_shortcuts(content) == ["⌥C", "⌘⇧M", "⌥M"]


def test_entry_shortcuts_reads_only_current_platform_fields():
    content = {"shortcuts": ["⌘1"], "shortcut_mac": "⌥C", "shortcuts_linux": ["⌥M"]}

    assert entry_shortcuts(content, platform=MAC) == ["⌘1", "⌥C"]
    assert entry_shortcuts(content, platform=LINUX) == ["⌘1", "⌥M"]


def test_entry_shortcuts_ignores_non_dict_entries():
    assert entry_shortcuts("https://example.com") == []


@pytest.mark.parametrize(
    "shortcut, accelerator",
    [
        ("⌘⇧T", "<Shift><Super>t"),
        ("⇧⌘T", "<Shift><Super>t"),
        ("⌃⌥T", "<Control><Alt>t"),
        ("⌥Space", "<Alt>space"),
        ("⌘9", "<Super>9"),
        ("⌘⇧.", "<Shift><Super>period"),
        ("⌘⇧⏎", "<Shift><Super>Return"),
        ("⌘↩", "<Super>Return"),
    ],
)
def test_to_linux_accelerator(shortcut, accelerator):
    assert to_linux_accelerator(shortcut) == accelerator


@pytest.mark.parametrize("shortcut", ["capslock", "caps_lock", "CapsLock"])
def test_caps_lock_is_bound_to_the_keyd_combination(shortcut):
    assert to_linux_accelerator(shortcut) == "<Control><Alt><Super>space"


@pytest.mark.parametrize("shortcut", ["right_command", "Right_Command", "rightcommand"])
def test_right_command_is_bound_to_the_keyd_combination(shortcut):
    assert to_linux_accelerator(shortcut) == "<Control><Alt><Super>r"
    assert keyd_remap(shortcut) == ("rightmeta", "C-A-M-r")


@pytest.mark.parametrize("shortcut", ["right_alt", "Right_Alt", "rightalt"])
def test_right_alt_is_bound_to_the_keyd_combination(shortcut):
    assert to_linux_accelerator(shortcut) == "<Control><Alt><Super>o"
    assert keyd_remap(shortcut) == ("rightalt", "C-A-M-o")


@pytest.mark.parametrize("shortcut", ["fn", "Fn", "FN"])
def test_fn_tap_is_bound_to_the_keyd_combination(shortcut):
    assert to_linux_accelerator(shortcut) == "<Control><Alt><Super>f"
    assert keyd_remap(shortcut) == ("fn", "overload(fn_hold, C-A-M-f)")


def test_keyd_remap_is_none_for_regular_shortcuts():
    assert keyd_remap("⌘⇧T") is None


@pytest.mark.parametrize("shortcut", ["right_gui", "right_gui_shift", "⌘⇧"])
def test_to_linux_accelerator_skips_unbindable(shortcut):
    assert to_linux_accelerator(shortcut) is None


def test_entry_shortcuts_adds_only_the_platform_specific_fields():
    content = {
        "shortcuts": ["⌥M"],
        "shortcut_mac": "⌘M",
        "shortcuts_linux": ["⌥W", "⌘⇧W"],
    }

    assert entry_shortcuts(content, "mac") == ["⌥M", "⌘M"]
    assert entry_shortcuts(content, "linux") == ["⌥M", "⌥W", "⌘⇧W"]


def test_entry_shortcuts_rejects_unknown_platforms():
    with pytest.raises(ValueError):
        entry_shortcuts({"shortcut": "⌥M"}, "windows")


def test_blacklisted_shortcut_raises():
    import pytest

    from python_search.shortcut.blacklisted_shortcuts import BlacklistedShortcutError

    for shortcut in ("⌘R", "⌘r", "⌘ R"):
        with pytest.raises(BlacklistedShortcutError, match="browser reload"):
            entry_shortcuts({"cmd": "x", "shortcuts": [shortcut]}, MAC)
    assert entry_shortcuts({"cmd": "x", "shortcuts": ["⌘⇧R"]}, MAC) == ["⌘⇧R"]

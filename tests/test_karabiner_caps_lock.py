from python_search.shortcut.mac_karabiner_elements import MacKarabinerElements


def _manipulators():
    return MacKarabinerElements(configuration=None).parse_mac_shortcut("capslock", {}, "launcher")["manipulators"]


def test_caps_lock_on_is_switched_off_and_still_launches():
    first = _manipulators()[0]
    assert first["from"] == {"key_code": "caps_lock", "modifiers": {"mandatory": ["caps_lock"]}}
    assert first["to"][0] == {"key_code": "caps_lock"}
    assert "run_key" in first["to"][1]["shell_command"]


def test_caps_lock_launches_whatever_modifiers_are_held():
    second = _manipulators()[1]
    assert second["from"] == {"key_code": "caps_lock", "modifiers": {"optional": ["any"]}}
    assert [list(step) for step in second["to"]] == [["shell_command"]]

import json
import os
from typing import List

from python_search.configuration.loader import ConfigurationLoader
from python_search.core_entities import Entry
from python_search.shortcut.shortcuts import entry_shortcuts


class EntriesLoader:
    """Class to access the current existing key"""

    @staticmethod
    def count_entries_from_disk() -> int:
        """
        Reload ``entries_main`` from disk and return how many keys exist in ``config.commands``.
        Same source as the Search UI (``load_entries_as_json`` / ``load_only_keys``).
        """
        ConfigurationLoader().reload()
        return len(ConfigurationLoader().load_entries())

    @staticmethod
    def load_only_keys() -> List[str]:
        """
        Return just the key names strings
        """
        keys = list(ConfigurationLoader().load_entries().keys())

        print("Loaded in total " + str(len(keys)) + " keys")

        return keys

    def load_entries(self) -> dict:
        return EntriesLoader.load_all_entries()

    def load_entries_as_json(self):
        import json

        result = {}
        for entry in EntriesLoader.load_all_entries():
            result[entry.key] = entry.get_serialized_value()

        return json.dumps(result)

    # Fields copied verbatim into the records print_entries hands the Rust launcher.
    DUMP_PASSTHROUGH_FIELDS = (
        "tags",
        "created_at",
        "description",
        "shortcut",
        "shortcuts",
        "shortcut_mac",
        "shortcuts_mac",
        "shortcut_linux",
        "shortcuts_linux",
        "app_mode",
        "focus_match",
        "app_focus_title",
        "directory",
        "browser",
        "new-window-non-cli",
    )

    @staticmethod
    def print_entries() -> None:
        """
        Write every entry as rich, machine readable JSON to stdout, for the Rust launcher.

        Anything the entries modules print while loading is sent to stderr so stdout stays valid JSON.
        """
        import contextlib
        import sys

        stdout = sys.stdout
        with contextlib.redirect_stdout(sys.stderr):
            records = EntriesLoader.entries_records()
        json.dump(records, stdout, ensure_ascii=False)
        stdout.flush()

    @staticmethod
    def entries_records() -> List[dict]:
        """The rich, machine readable form of every entry, printed by print_entries."""
        entries = ConfigurationLoader().load_entries()

        records = []
        for key, value in entries.items():
            entry = Entry(key, value)
            record = {
                "key": key,
                "type": entry.get_type_str(),
                # Newlines kept: the launcher's detail pane shows the content line by line, and
                # its rows flatten it to one line themselves.
                "content": entry.get_content_str(),
            }
            if isinstance(value, dict):
                for field in EntriesLoader.DUMP_PASSTHROUGH_FIELDS:
                    if field in value:
                        record[field.replace("-", "_")] = EntriesLoader._jsonable(value[field])
                # The launcher shows every shortcut bound on this platform, including
                # shortcut_mac/shortcuts_mac (or the linux variants), resolved here in one list.
                shortcuts = entry_shortcuts(value)
                if shortcuts:
                    record["shortcuts"] = shortcuts
            records.append(record)
        return records

    @staticmethod
    def _jsonable(value):
        """Keep JSON native values as they are, stringify anything else (callables, class objects)."""
        if value is None or isinstance(value, (bool, int, float, str)):
            return value
        if isinstance(value, (list, tuple)):
            return [EntriesLoader._jsonable(item) for item in value]
        if isinstance(value, dict):
            return {str(k): EntriesLoader._jsonable(v) for k, v in value.items()}
        return str(value)

    @staticmethod
    def load_all_entries() -> List[Entry]:
        """
        Return just the key names strings
        """

        entries = ConfigurationLoader().load_entries()
        return EntriesLoader.convert_to_list_of_entries(entries)

    @staticmethod
    def convert_to_list_of_entries(entries: dict) -> List[Entry]:
        for key, value in entries.items():
            yield Entry(key, value)


if __name__ == "__main__":
    import fire

    fire.Fire(EntriesLoader)

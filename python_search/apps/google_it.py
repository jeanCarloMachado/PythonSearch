import os
import subprocess

from python_search.apps.notification_ui import send_notification


class GoogleIt:
    def search(self, content):
        send_notification(f"Searching for {content} in Google")

        url = "http://www.google.com/search?q=" + content

        if content.startswith("http://") or content.startswith("https://"):
            url = content

        os.system(f'browser open "{url}"')

    def ask_then_search(self):
        content = subprocess.run(
            [
                os.path.expanduser("~/.local/bin/collect_input_rust"),
                "--name",
                "Search Google",
                "--prefill-with-clipboard",
            ],
            capture_output=True,
            text=True,
            check=True,
        ).stdout
        self.search(content)


def main():
    import fire

    fire.Fire(GoogleIt())


if __name__ == "__main__":
    main()

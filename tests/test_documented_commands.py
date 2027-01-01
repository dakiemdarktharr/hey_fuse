"""Check local command examples against both full builds without running any commands."""
import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]


def read(path):
    return (ROOT / path).read_text(encoding="utf-8")


def quoted(text):
    return [word.casefold() for word in re.findall(r'"([^"]+)"', text)]


class DocumentedCommands(unittest.TestCase):
    def test_examples_are_whole_command_names_in_both_builds(self):
        # Enter without a slash accepts a full label or alias, not a partial suggestion.
        cs = read("src/Fuse.App/App.xaml.cs")
        rust = read("rust/app/src/app/requests.rs")
        examples = []
        for line in read("docs/getting-started.md").splitlines():
            if "chạy lại bài tập" in line or "replay the practice" in line:
                examples.extend(("practice", phrase) for phrase in quoted(line))
        for line in read("PRIVACY.md").splitlines():
            phrases = quoted(line)
            if "brand.json" in line:
                half = len(phrases) // 2
                examples.extend(("showBrand" if i < half else "deleteBrand", phrase) for i, phrase in enumerate(phrases))
            if "skills.json" in line:
                examples.extend(("deleteSkillLog", phrase) for phrase in phrases)
        self.assertEqual(len(examples), 12)
        for command, phrase in examples:
            with self.subTest(command=command, phrase=phrase):
                entry = re.search(r'new\("' + command + r'", ("[^"]+", \[[^\]]+\])', cs)
                cs_names = quoted(entry[1])
                entry = re.search(r'add\("' + command + r'", ("[^"]+"), &(\[[^\]]+\]|\w+)', rust)
                aliases = entry[2]
                if not aliases.startswith("["):
                    aliases = re.search(r"let " + aliases + r" = (\[[^\]]+\])", rust)[1]
                rust_names = quoted(entry[1] + aliases)
                self.assertEqual((phrase in cs_names, phrase in rust_names), (True, True))


if __name__ == "__main__":
    unittest.main()

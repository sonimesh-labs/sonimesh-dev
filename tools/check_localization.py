"""Check the committed desktop and Android catalogs; no local .dev files are needed."""
import argparse
from collections import Counter
import json
from pathlib import Path
import re
import sys
import unittest
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
LOCALES = ("zh-Hans", "zh-Hant", "ja", "ko", "es", "pt-BR")
QUALIFIERS = ("b+zh+Hans", "b+zh+Hant", "ja", "ko", "es", "pt-rBR")


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate key: {key}")
        result[key] = value
    return result


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique_object)


def read_xml(path):
    strings = []
    for node in ET.parse(path).getroot():
        if node.tag == "string" and node.get("translatable") != "false":
            strings.append((node.attrib["name"], "".join(node.itertext())))
    return unique_object(strings)


def placeholders(value, android=False):
    pattern = r"%(?:\d+\$)?[sdif]" if android else r"\{\w+\}"
    return Counter(re.findall(pattern, value.replace("%%", "") if android else value))


def compare(source, translated, label, android=False):
    errors = []
    missing = source.keys() - translated.keys()
    extra = translated.keys() - source.keys()
    if missing:
        errors.append(f"{label}: missing {', '.join(sorted(missing))}")
    if extra:
        errors.append(f"{label}: unknown {', '.join(sorted(extra))}")
    for key in source.keys() & translated.keys():
        value = translated[key]
        if not isinstance(value, str) or not value.strip():
            errors.append(f"{label}: empty or non-string value for {key}")
        elif placeholders(source[key], android) != placeholders(value, android):
            errors.append(f"{label}: placeholder mismatch for {key}")
    return errors


def check(root):
    errors = []
    desktop = root / "apps/desktop-ui/src/locales"
    source = read_json(desktop / "en.json")
    native = (root / "tools/paired-lab-control/src/lib.rs").read_text(encoding="utf-8")
    statuses = re.findall(r'(?:status:\s*|snapshot\.status\s*=\s*)"([A-Z][^"]+)"', native)
    statuses += re.findall(r'const (?:CONTROL|MEDIA)_PORT_IN_USE: &str = "([^"]+)"', native)
    errors.extend(f"en: missing native listener status: {status}" for status in statuses if status not in source)
    errors.extend(f"en: source key differs from text: {key}" for key, value in source.items() if key != value)
    for locale in LOCALES:
        errors.extend(compare(source, read_json(desktop / f"{locale}.json"), locale))
    for module in ("app", "opus-spike"):
        resources = root / f"apps/android/{module}/src/main/res"
        source = read_xml(resources / "values/strings.xml")
        config = ET.parse(resources / "xml/locales_config.xml").getroot()
        tags = [node.attrib["{http://schemas.android.com/apk/res/android}name"] for node in config]
        if set(tags) != {"en", *LOCALES} or len(tags) != len(set(tags)):
            errors.append(f"{module}: locale configuration must contain English and the six supported languages once")
        for locale, qualifier in zip(LOCALES, QUALIFIERS):
            errors.extend(compare(source, read_xml(resources / f"values-{qualifier}/strings.xml"), f"{module}/{locale}", android=True))
    return errors


class ValidationTests(unittest.TestCase):
    def test_removed_key_is_rejected(self):
        self.assertTrue(compare({"Ready": "Ready"}, {}, "test"))

    def test_placeholder_change_is_rejected(self):
        self.assertTrue(compare({"a": "Hello {device}"}, {"a": "Hola {name}"}, "test"))
        self.assertTrue(compare({"a": "%1$s: %2$d"}, {"a": "%2$s: %1$s"}, "test", True))

    def test_placeholder_reordering_is_valid(self):
        self.assertFalse(compare({"a": "%1$s: %2$d"}, {"a": "%2$d: %1$s"}, "test", True))

    def test_duplicates_and_blank_values_are_rejected(self):
        with self.assertRaises(ValueError):
            unique_object([("a", "first"), ("a", "second")])
        self.assertTrue(compare({"a": "Hello"}, {"a": " "}, "test"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        unittest.main(argv=[sys.argv[0]])
    else:
        try:
            errors = check(ROOT)
        except (ValueError, KeyError, OSError, ET.ParseError) as error:
            errors = [str(error)]
        for error in errors:
            print(error)
        if errors:
            sys.exit(1)
        print("Localization catalogs, locale declarations, and placeholders are complete.")

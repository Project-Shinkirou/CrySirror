"""Regression tests for the reviewed nightly replay rules."""
import json
import tomllib
import unittest
from unittest.mock import patch

import nightly


def entry(deps):
    return (
        '[[package]]\nname = "zip"\nversion = "9.10.1"\n'
        'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
        'checksum = "' + "a" * 64 + '"\ndependencies = [\n'
        + "".join(f" {json.dumps(name)},\n" for name in deps) + "]\n"
    )


class ZipReplay(unittest.TestCase):
    def setUp(self):
        self.locks = {
            "base": "version = 4\npackage = []",
            "adapter": entry(["flate2", "windows-sys 0.61.2", "zopfli"]),
            "upstream": entry(["aes", "flate2", "windows-sys 0.101.0"]),
            "tree": entry(["marker"]).replace(' "marker",', '<<<<<<< adapter\n=======\n>>>>>>> upstream'),
        }

    def merge(self):
        with patch.object(nightly, "git", lambda _, path: self.locks[path.split(":")[0]].strip()):
            return nightly.merge_zip_features("base", "adapter", "upstream", "tree")

    def test_cargo_feature_union(self):
        self.assertEqual(tomllib.loads(self.merge()), tomllib.loads(
            entry(["aes", "flate2", "windows-sys 0.101.0", "zopfli"])))

    def test_shared_windows_binding_keeps_both_feature_sets(self):
        self.locks["adapter"] = entry(["flate2", "windows-sys 0.101.0", "zopfli"])
        self.assertEqual(tomllib.loads(self.merge()), tomllib.loads(
            entry(["aes", "flate2", "windows-sys 0.101.0", "zopfli"])))

    def test_missing_unknown_or_multiple_windows_bindings_require_review(self):
        for side in ("adapter", "upstream"):
            for bindings in ([], ["windows-sys 0.59.0"],
                             ["windows-sys 0.61.2", "windows-sys 0.101.0"]):
                with self.subTest(side=side, bindings=bindings), patch.dict(self.locks):
                    extra = "zopfli" if side == "adapter" else "aes"
                    self.locks[side] = entry(["flate2", *bindings, extra])
                    with self.assertRaises(ValueError):
                        self.merge()

    def test_changed_package_or_sdk_feature_requires_review(self):
        for old, new in [("9.10.1", "9.10.2"), ("zopfli", "other"), ("a" * 64, "b" * 64)]:
            with self.subTest(old=old), patch.dict(self.locks):
                self.locks["adapter"] = self.locks["adapter"].replace(old, new)
                with self.assertRaises(ValueError):
                    self.merge()

    def test_existing_zip_and_unrelated_conflicts_require_review(self):
        with patch.dict(self.locks, base=self.locks["adapter"]):
            with self.assertRaises(ValueError):
                self.merge()
        self.locks["tree"] += '[[package]]\n<<<<<<< unrelated\n'
        with self.assertRaises(ValueError):
            self.merge()


class PsdReplay(unittest.TestCase):
    def test_only_reviewed_blobs_preserve_the_neutral_assertion(self):
        white = "        assert_eq!(op.apply([255; 3]), [255; 3]);"
        gray = "        assert_eq!(op.apply([128; 3]), [128; 3]);"
        source = "before\n" + white + "\nafter"
        with patch.object(nightly, "git", side_effect=[*nightly.PSD_BLOBS, source]):
            result = nightly.merge_psd_color("base", "adapter", "upstream")
        self.assertEqual(result, "before\n" + white + "\n" + gray + "\nafter\n")

    def test_each_unreviewed_input_fails_closed(self):
        for index in range(3):
            changed = list(nightly.PSD_BLOBS)
            changed[index] = "0" * 40
            with self.subTest(index=index), patch.object(nightly, "git", side_effect=changed):
                with self.assertRaises(ValueError):
                    nightly.merge_psd_color("base", "adapter", "upstream")

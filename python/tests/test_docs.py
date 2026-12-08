import os
import re
import sys
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "python"))

import spm_ctypes as spm

LIBRARY = os.environ.get("SPM_LIBRARY", "")
SETTINGS = os.path.join(ROOT, "docs", "settings.md")
ROW = re.compile(r"^\| `(?P<name>[a-z_]+)` \| (?P<minimum>\d+)\.\.(?P<maximum>\d+) \| (?P<default>[^|]+) \|", re.M)


class SettingsDocumentTest(unittest.TestCase):
	def test_every_setting_is_documented_with_its_range_and_default(self):
		if not os.path.isfile(LIBRARY):
			self.skipTest("no library")
		if not os.path.isfile(SETTINGS):
			self.skipTest("no docs")
		with open(SETTINGS, encoding="utf-8") as f:
			rows = {m["name"]: m for m in ROW.finditer(f.read())}
		catalogue = spm.Library.load(LIBRARY).settings
		self.assertEqual(sorted(rows), sorted(info.name for info in catalogue))
		for info in catalogue:
			with self.subTest(setting=info.name):
				row = rows[info.name]
				maximum = info.maximum
				if info.name == "voice":
					self.assertIn(maximum, (9, 10))
					maximum = 10
				self.assertEqual((int(row["minimum"]), int(row["maximum"])), (info.minimum, maximum))
				default = row["default"].split()[0]
				self.assertEqual(default, "unset" if info.default is None else str(info.default))


if __name__ == "__main__":
	unittest.main()

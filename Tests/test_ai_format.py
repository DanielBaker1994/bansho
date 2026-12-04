#!/usr/bin/env python3
"""ai_format — the AI view's rich-text copy (pandoc + Outlook styling).

    python3 Tests/test_ai_format.py
"""
from __future__ import annotations

import os
import sys
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
sys.path.insert(0, os.path.join(ROOT, "pylib"))

import ai_format as ai

PANDOC = "/opt/homebrew/bin/pandoc"


class RichTextRules(unittest.TestCase):
    def test_outlook_keeps_tables(self):
        md = "| a | b |\n| --- | --- |\n| 1 | 2 |"
        self.assertEqual(ai.markdown_for(md, "outlook"), md)

    @unittest.skipUnless(os.access(PANDOC, os.X_OK), "pandoc missing")
    def test_warning_alert_styled_inline(self):
        h = ai.html("> [!WARNING]\n> Mind the gap\n", "outlook", PANDOC)
        self.assertIsNotNone(h)
        self.assertNotIn('class="warning"', h)
        self.assertIn("border-left:3px solid #9a6700", h)
        self.assertIn('font-weight:bold;color:#9a6700">Warning', h)
        self.assertIn("Mind the gap", h)


if __name__ == "__main__":
    unittest.main(verbosity=2)

# ActionCraft V2. Copyright (C) 2026-2027 Arrestis and contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Downloads the AI model for ActionCraft's Setup page. Prints one JSON line for each step of progress."""
import json
import sys

import ai
import progress


def say(text):
    print(json.dumps({"text": text, "at": progress.fraction(text)}), flush=True)


try:
    ai._fetch("tencent/Hunyuan3D-2mv", "hunyuan3d-dit-v2-mv", say)
except Exception as e:
    print(json.dumps({"error": str(e)}), flush=True)
    sys.exit(1)

# Contributing to ActionCraft

Thanks for helping! ActionCraft is GPL-3.0-or-later, and anything you contribute is shared under the same licence.

- Build with `cargo build` and run the tests with `cargo test`.
- Blender-side changes go in `blender/actioncraft_bridge.py`. Every operation must write a JSON report with `ok` and `message`, even when it fails.
- Keep units in millimetres. The viewport is Y-up; exported STLs are Z-up.
- Keep the interface friendly for non-technical makers: plain words, clear buttons.
- Please open an issue before starting large changes.

# ActionCraft V2

Makes a 3D sculpt from pictures, then turns it into a posable action figure you can print. A Windows app in one window:

- **Sculpt** makes a 3D model from front, side and back pictures, on your own graphics card.
- **Joints** is [JointSmith](../jointsmith): it cuts the sculpt into parts with joints that fit your printer.
- **Setup** downloads everything sculpting needs, with progress bars. It can be paused, and carries on where it stopped.

Background programs run with no windows. **Background log** shows what they are doing.

## Install

Download `ActionCraft-V2-…-Windows-Setup.exe` from the [Releases page](https://github.com/Arrestis/ActionCraft/releases). It isn't signed with a paid certificate, so Windows will warn you: choose **More info**, then **Run anyway**.

Joints works straight away. For Sculpt, open **Setup** and press Install.

| | Needs |
| --- | --- |
| Joints | Windows 10 or 11, 64-bit |
| Basic sculpting | About 400 MB of downloads |
| AI sculpting | An NVIDIA card with about 6 GB of memory or more, about 9 GB of downloads, and about 25 GB of free space |

If `Photo to 3D` is already on your desktop, the app uses its downloads and models where they are.

Removing the app leaves your models and the downloads in the folder shown in Setup.

## Build it

```
npm ci
npm start        # run it
npm run dist     # make the installer, on Windows
```

`src` is the app, `ui` its window, `photo` the sculpting engine (Python), and `build` the icon. `build/make-icon.py` makes the icon from `build/art.jpg`. Set `ACTIONCRAFT_SELFTEST` to a file path to run the self-test the release uses.

## Licence

GPL-3.0-or-later, the same as the rest of this repository. [THIRD-PARTY.md](THIRD-PARTY.md) lists the other software. Hunyuan3D is an optional download with its own, more limited licence.

## What's new in v{{VERSION}}

- **da Vinci Engine & Anatomy Info System (offline):** Vitruvian Man / 8-head canon and Gray's Anatomy landmarks, with Classical Adult, Heroic Action Figure and Stylized / Bulky presets.
- **Live da Vinci Anatomy Guide in the Cut and Add Joints tabs:** target % height, actual % height, delta in mm and placement note for the selected cut or joint; **Snap to da Vinci Ratio** per cut / joint; **Apply da Vinci Guide to All**; synchronised 2D overlay lines in the 3D viewport and over full-resolution reference photos.
- **Torso waist and across-the-shoulder mis-cuts fixed:** flat horizontal cuts in the deltoid / acromion band (78–85%) are blocked; shoulder cuts are vertical / angled axillary-to-acromion arm-socket planes; the torso clamshell stays continuous unless you explicitly enable the Diaphragm / Ab Crunch split (63–65%) or the Pelvic / Beltline split (58–60%). **Lock Torso / Fix Waist & Shoulder Cuts** repairs invalid flat cuts in one click.
- **Blender bridge:** auto-split and the new `davinci` operation enforce the same torso and shoulder rules.

## Downloads — pick the file for your computer

| Computer | File |
|---|---|
| Windows 10/11, most PCs (64-bit) | `ActionCraft-v{{VERSION}}-windows-x64.zip` |
| Windows 10/11, 32-bit | `ActionCraft-v{{VERSION}}-windows-x86.zip` |
| Windows 11 on ARM (Snapdragon) | `ActionCraft-v{{VERSION}}-windows-arm64.zip` |
| Mac with Apple Silicon (M1 and newer) | `ActionCraft-v{{VERSION}}-macos-arm64.tar.gz` |
| Mac with an Intel processor | `ActionCraft-v{{VERSION}}-macos-x64.tar.gz` |
| Any Mac (Intel or Apple Silicon) | `ActionCraft-v{{VERSION}}-macos-universal.tar.gz` (one file, both kinds of Mac) |
| Ubuntu, Debian, Mint, Pop!_OS, Zorin | `ActionCraft-v{{VERSION}}-linux-x64.deb` (ARM: `-linux-arm64.deb`) — `sudo apt install ./ActionCraft-…deb` |
| Fedora, RHEL, openSUSE | `ActionCraft-v{{VERSION}}-linux-x64.rpm` (ARM: `-linux-arm64.rpm`) — `sudo dnf install ./ActionCraft-…rpm` |
| Any Linux, nothing to install | `ActionCraft-v{{VERSION}}-linux-x64.AppImage` (ARM: `-linux-arm64.AppImage`) — `chmod +x` and run |
| Any Linux, just the program | `ActionCraft-v{{VERSION}}-linux-x64.tar.gz` / `-linux-arm64.tar.gz` |

The `.zip` / `.tar.gz` archives hold only the program, its licence and the manuals, and use the Blender you already have (ActionCraft finds it, or click **Find Blender…**). The Linux x64 `.deb` and `.AppImage` include Blender 4.5 LTS. Linux builds need glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and later).

**Installers with Blender included** (when they built for this release): Windows `.msi` / `-setup.exe` / `-portable.zip`, macOS `.dmg` (incl. `universal`), and an Arch `PKGBUILD`.

**Checking a download:** every file has a matching `.sha256`, and `SHA256SUMS.txt` lists them all
(`sha256sum -c SHA256SUMS.txt --ignore-missing` on Linux, `shasum -a 256 -c` on macOS, `Get-FileHash` on Windows).

**First launch on a Mac:** the app isn't notarised — right-click it → **Open** once, or run `xattr -dr com.apple.quarantine actioncraft`.

New here? The plain-language **[User Manual](https://github.com/{{REPO}}/blob/{{TAG}}/USER_MANUAL.md)** walks through every step. It's also inside the app: click **?** (or press F1).

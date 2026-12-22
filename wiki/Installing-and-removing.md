# Installing and removing

There is no download of the new app yet. The installers will be on the [releases page](https://github.com/wittywilla/WittyReader/releases):

| You have | Download |
|---|---|
| Windows 10 or later | `wittyreader-<version>-windows-amd64-setup.exe` |
| A Mac with Apple silicon | `wittyreader-<version>-macos-arm64.dmg` |
| A Mac with an Intel chip | `wittyreader-<version>-macos-x86_64.dmg` |
| Debian, Ubuntu and relatives | `wittyreader-<version>-linux-amd64.deb` |
| Fedora and relatives | `wittyreader-<version>-linux-amd64.rpm` |
| Arch and relatives | `wittyreader-<version>-linux-amd64.pkg.tar.zst` |
| Any other Linux | `wittyreader-<version>-linux-amd64.tar.gz`: unpack it and run `wittyreader` |

Nothing else has to be installed. The installers aren't signed yet, so Windows and macOS warn about them. Installed, the app is offered for `.epub`, `.pdf` and `.cbz` files under **Open with**, and doesn't take them from the app that opens them now.

## What it keeps, and where

Your books stay where they are. Your notes, places and settings are in the app's folder, for each account of the computer:

| System | Folder |
|---|---|
| Windows | `%APPDATA%\WittyReader` |
| macOS | `~/Library/Application Support/WittyReader` |
| Linux | `~/.local/share/com.wittywilla.wittyreader` |

**Deleting that folder loses your notes, for good.** [Save a backup](Notes-and-backups) first. Updating never touches it.

## Removing it

- **Windows:** in Settings, Apps. It asks whether your notes and settings go too. Silently (`/S`) they stay, unless you add `/RemoveData`.
- **macOS:** open **Uninstall WittyReader** in the disk image. It lists what it found and asks first. Or drag the app to the Bin, which keeps your notes.
- **Linux:** with your package manager. It leaves the folder above, for you to delete.

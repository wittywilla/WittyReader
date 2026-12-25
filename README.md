# WittyReader

Read and annotate books, PDFs and comics on your own device, with no server and nothing uploaded. You need it if you want the Witty readers without running a WittyMediaServer.

It's a standalone app for Windows, macOS and Linux, not a server module. It's part of the [WittyMediaServer](https://github.com/wittywilla/WittyMediaServer) family ([wittymediaserver.com](https://wittymediaserver.com)): it reads with the same reader modules as the server, and draws its pages with the same crates and themes as the family's other apps.

**0.10.0 is being built.** It compiles, and its readers open books without a window. The window itself has not been tried on any system yet, and there are no downloads.

## What it does

**Your library**

- **Add files or folders:** with the buttons, Ctrl+O, by dropping them on the window, or with your system's *Open with*. Your files stay where they are, and new ones in a folder appear on their own.
- **Continue reading**, search, filters, and sorting by last read, added, title or author. **Series and authors** groups your books.
- **A page for each book:** read it, see its notes, export them, or take it out of the library.

**Reading**

- **Books (EPUB)** with [WittyEbook](https://github.com/wittywilla/WittyEbook), **PDFs** with [WittyPDF](https://github.com/wittywilla/WittyPDF), and **comics (CBZ)** with [WittyComics](https://github.com/wittywilla/WittyComics). They open where you left them.
- **Contents, search, bookmarks, footnotes over the page, and a zoom** or text size.
- **One page, two, or scrolling**; page colors, brightness and warmth; how PDFs and comics fit and which side they are read from.
- **Time left**, from your own reading pace.
- **Highlights and notes** in books and PDFs, with quotes you can copy with their source, and a **pen** with pressure in books, PDFs and comics. **Undo and redo** for all of them.
- **Read aloud** in your system's own voices, a sentence at a time, at your speed.
- **Look up a word** on your device. An English dictionary comes with the app.

**Your own server**

- Connect a WittyMediaServer with a code, read its books here, and keep copies for when you are away from it. Your place is the same on both. Up to eight servers, with a menu to choose.

**Notes**

- Every note of every book on one page, with filters and a search. Save what you see as Markdown, or as a file to bring in on another device, all of them or one book's.
- **A renamed or copied file is the same book**, with the same place and notes.

**Your look**

- The Looks and themes of the server, **Match this device**, themes from a ZIP, and **a theme maker**: choose three colors, and save it as such a ZIP.
- **Space used** says what books, copies and notes take, and deletes the copies.

**Private**

- Nothing is uploaded, there is no account, and it works with no network. Only if you connect a server of your own does the app talk to it, and to nothing else. Copy-protected (DRM) books are refused.

What the older app could do, and what this one can so far, is in [the parity list](docs/plans/parity/WITTYREADER.md). The guides are in [wiki/](wiki/Home.md).

## Keys

| Key | What it does |
|---|---|
| Space, Shift+Space | The next page, the one before |
| ← → | The other page, on the side the arrow points to |
| Page Up, Page Down, Home, End | Back, on, to the start, to the end |
| Ctrl+O | Add files |
| Ctrl+F | Search in the book |
| Ctrl+D | Bookmark the page |
| Ctrl+K | Display: layout, page colors, light |
| Ctrl+T | Contents |
| Ctrl+Z, Ctrl+Y | Undo, redo (marks and drawings) |
| Ctrl+C | Copy the words you selected |
| Ctrl+E | Look up the word you selected |
| Ctrl+L | Read aloud, or stop |
| Ctrl+P | Pause the voice, or go on |
| Ctrl++, Ctrl+−, Ctrl+0 | Larger, smaller, as usual |
| Ctrl+, | Settings |
| Ctrl+[ | Back to the page before |
| Esc | Back: closes what is open, then the book |

The foot of an open book names the keys, remote buttons, controller buttons or touches of what you are using. With a mouse it names none. A controller's shoulder buttons turn pages.

With a remote, or with **Use on a TV** turned on under **How it looks**, left and right turn the page, and OK or up brings the menu
back. Down goes from the menu to the foot, and from there to the page.

On a Mac, Command does what Ctrl does.

## Building

You need [Rust](https://rustup.rs), git, unzip, and [Node.js](https://nodejs.org) 26 for the pages the modules bring for a server. On Linux also `libudev-dev`. Whoever uses the app needs none of them.

```bash
packaging/build.sh out
```

It builds the app and its readers into `out/`, which runs from there. [packaging/modules.txt](packaging/modules.txt) says which version of each reader comes with it. Then, for an installer: `out/wittyreader --check` says whether it starts, without opening a window.

- **macOS:** `packaging/macos/bundle.sh out dist`
- **Linux:** `packaging/linux/package.sh out dist`, with [nfpm](https://nfpm.goreleaser.com)
- **Windows:** `makensis /DVERSION=… /DDIST=…\out /DOUT=…\setup.exe packaging\windows\installer.nsi`, with NSIS

How it is put together:

- `crates/wittyreader` is all of it but the window: the library, the notes, the app's pages and the modules, through `witty-app` of [WittyMediaSDK](https://github.com/wittywilla/WittyMediaSDK).
- `crates/wittyreader-app` is the window, on WittyMediaSDK's `witty-shell` and `witty-page`.
- `cargo run -p wittyreader --example proof -- <folder of modules> <an empty folder>` opens a made-up book, PDF and comic with no window, and checks that each opens again where it was left.
- `dictionaries/en.wittydict` is the English dictionary, made from the release `dictionaries/SOURCE` names: `cargo run --release -p wittyreader --example dictionary -- <its zip>`. The app reads every `.wittydict` in `dictionaries`, beside its modules or in its own folder.
- `WITTYREADER_MODULES` names another folder of modules, and `WITTY_APP_DATA` another folder for what the app keeps.

## Releasing

Raise `version` in `Cargo.toml`, then run the *Release* workflow (`tag.yml`) with that version. It tags the commit, and the tag builds every installer and publishes them. A version with a suffix such as `-beta` is a prerelease. Nothing is signed yet, so Windows and macOS warn.

## License

GNU GPL v3.0 or later: see [LICENSE](LICENSE) and [NOTICE](NOTICE). If you redistribute it or build on it, please keep the NOTICE attribution. The reader modules that come with it are under the GNU AGPL v3.0 or later. The English dictionary is the [Open English Wordnet](https://en-word.net) 2026, by the Open English Wordnet team, derived from Princeton WordNet, under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), converted to the app's own file. Every other part is listed in the app and beside it, with its license.

## Legal

WittyReader is an independent open-source project. It isn't associated with, sponsored by or
endorsed by any publisher, rights holder, service or other media software project. No books come
with it, and it doesn't check the ones you open: you're responsible for having the rights to them.
Any third-party names here only describe what it works
with, and belong to their owners. It's provided “as is”, with no warranty; see [LICENSE](LICENSE).
Local law applies to how you use it. This isn't legal advice.

# Changelog

What changed in WittyReader, newest first. What changed before it had a repository of its own is in the
[WittyMediaServer changelog](https://github.com/wittywilla/WittyMediaServer/blob/master/CHANGELOG.md).

## 0.10.0-alpha (not released yet)

- **A new app, written in Rust.** There is no browser inside any more: the window, the text and the pages are drawn by the same
  crates as WittyMediaClient, and look the same on Windows, macOS and Linux. Nothing has to be installed beside it.
- **A start page** that says what the app does and offers three ways to begin: open a book, add a folder, or connect to a server.
- **The book you read last comes first**, with a button to go on. Pages stand in the middle of wide windows, with two columns where
  there are two groups.
- **Made for a TV too.** Turn on **Use on a TV** under **How it looks**: words are large enough to read from a sofa, the page of a
  book has the whole screen, and OK or up brings the menu back. Down goes on to the foot, and from there back to the page.
- **When a file can't be opened, a page says why in plain words**, such as a locked PDF or a damaged book, and what you can do.
- **Contents, search, notes and display stand beside the page**, not over it, where there is room. The contents show where you are.
- **Your files stay where they are.** The app no longer copies them. Add files, or a **folder** it keeps looking through.
- **The reader modules of the server read your books**, the very same programs, with your notes kept in the same form.
- **Zoom** in PDFs and comics, and a **text size** for books.
- **Reading choices:** one page, two or scrolling; page colors, brightness and warmth; fit and reading side for PDFs and comics;
  footnotes over the page; time left.
- **A renamed, moved or copied book is the same book**, with your place and notes. It is known by what is in the file. What you
  delete in one copy doesn't come back from another.
- **Notes** say their chapter and page, are saved as filtered or per book (as Markdown or as a file for another device), colors can
  be given a meaning, which the Markdown explains, and marks, changed words and drawings can be undone and redone.
- **Drawing on comics** too, and how strong a line is, from solid to very light. Every tool keeps its own color, width and strength.
- **The foot of a book names what is in your hand:** keys, a controller's own buttons, a remote or touches. Shift+Space turns back.
- **Make a theme** from a page, a color for words and an accent. The rest is worked out so that it can be read. It is saved as the
  same ZIP the app brings in.
- **Space used** in Settings: books, copies, notes and covers, with one button that deletes every copy.
- **A book's own look:** its pictures and drawings show in the text, and where it brings fonts you can read it in them.
- **PDFs:** the app can highlight words and read pages aloud. It waits for a PDF module that gives the words in the form the SDK reads.
- **Several servers**, up to eight, with a menu to choose one, a code a phone can scan, and plain words when one can't be reached.
- **A backup of every note in one file**, which brings them back on another device to the same books, whatever
  their files are called, never twice and never over words of yours.
- **Letters, margins and space between lines** are set once, for books of every kind. A book without a cover gets a drawn one.
- **Reading aloud** in the voices of your own device, a sentence at a time, with the sentence marked. The app sends nothing anywhere for it.
- **Your own server:** connect a WittyMediaServer with a code, read its books, and keep copies for when you are away. Your place is
  kept on both sides. The sign-in is in your system's store for secrets.
- **Look up a word** on your device, by its base form too. An English dictionary comes with the app: the
  [Open English Wordnet](https://en-word.net) 2026, under CC BY 4.0.
- **Every part's license** can be read in About WittyReader.
- **Gone:** the web app, as a server's own pages read books in a browser. **Not there yet:** highlights and reading aloud in PDFs.
- The library of the older app isn't taken over: add your files again. Its notes can't be brought in.

## 0.2.0 (not released yet)

- **A new icon** in the WittyMediaServer family's look: a ring with an open book inside and a coral dot, on the dark tile, at every size each system asks for (favicon, home-screen and maskable icons, and the desktop app's icons for macOS, Windows and Linux), with a disk-image background and installer pictures. All are drawn by WittyMediaServer's genicon: `scripts/sync-brand.sh` redraws them.
- **Every screen but the book is now a server-driven page (SDUI).** The library, a book's page, the notes list, Import, Settings and
  the welcome page are documents of the server's catalogue (revision 7) made on the device by a local page provider and drawn by the
  server's own renderer, copied into `src/web/` by `scripts/sync-web.mjs` (never edited: `npm test` checks every file's hash and, beside
  a server checkout, the server's file). The reading surface stays native. How and why: `docs/SDUI-ARCHITECTURE.md`.
- **A notes page** lists every highlight, bookmark and drawing from every book, with filters (book, type, colour, only with a written
  note) and a search, and exports what is shown as Markdown or as backup files (one per book, in a ZIP when there are several).
- **Look and Theme, as on the server.** The fifteen built-in themes (Witty, Midnight, Cinema, Evergreen, True black, Light, Paper, High
  contrast, Aero Day, Aero Aurora, Aero Meadow, Aero Sunset, Cable blue, Satellite, Teletext) and the fourteen Looks (finish, shape, type
  and density: glass, gloss and bevel on Aero, block type on Retro) are in Settings, with Match this device. The first start offers the
  choice. **Import a theme** takes a ZIP of `theme.json`, `theme.css` and fonts or pictures, by the server's rules (variables and fonts
  only, nothing that reaches another site). The app's wordmark takes the theme's brand colour. A book's page colours (page, sepia, night)
  are the reader's own and don't change with the app's theme.
- **Built and tested with the reader plugins 0.3.0** (WittyInk, WittyEbook, WittyPDF, WittyComics), now AGPL-3.0-or-later.
  `scripts/dev-modules.mjs` builds against plugin checkouts beside this one, before they're released; `package-lock.json`
  moves to their 0.3.0 commits once they are.
- The version Settings shows comes from `package.json`, so it can't be left behind again.
- 0.1.2 was never released: what it had is below, and comes with 0.2.0.

## 0.1.2 (never released)

- **Up to date with the reader plugins**, with pdf.js 6.4.299 and its image decoders, so scanned PDFs show their pictures. A PDF is
  read in pieces as you go instead of whole: opening a 96 MB comic PDF reads 7 MB to show its first page. A PDF that can't be
  read from the device says so instead of loading forever. (#7)
- **Comics are read a page at a time** from the stored file instead of unpacked whole, so a large one no longer needs three
  times its size in memory to open: 0.13 MB read to open a 43 MB comic. A password-protected comic says so. (#11)
- **Finished means finished.** A comic or PDF read to its last page, or a book read to its last words, shows as finished, and
  the library's percentage is the reader's own (it counted chapters for books, and stopped a page short for comics). A save can
  no longer undo another. (#9)
- **On a phone**, the menu of a book in the left column stays on the screen. **With a keyboard or screen reader**, the book menu
  and Settings take the focus and give it back, the arrow keys move through the menu, and a cover says its format. (#10)
- Sorting by author puts the books with no author after the others, not before. (#16)
- A copy-protected EPUB is refused when you add it, with a plain message, instead of opening to unreadable chapters. An EPUB whose fonts are merely scrambled opens as usual.
- WittyReader now has real installers: a setup wizard for Windows, a disk image for macOS, and `.deb`, `.rpm` and AppImage for
  Linux. It's the same app in its own window, served through an address of its own, with the same security policy. The only thing
  it can reach outside itself is the dictionary, and only once you turn that on. The zip stays for people who host it themselves.
- Once installed, `.epub`, `.pdf` and `.cbz` files open in it from your system, and go into the library the same way as added books.
  It joins the Open with list and never takes a file type from another program.
- Removing it asks whether to delete your library, notes and settings too, and says plainly that this can't be undone. Silently on
  Windows it keeps them, unless given `/RemoveData`. macOS has an uninstaller that lists everything and asks first, and Linux
  packages say what's left in your home folder and how to remove it.
- A file opened from the system while another book is open now closes that book properly first.
- A fresh checkout builds again: two of the reader plugins were locked to versions older than the others needed.
- WittyReader is now a project of its own, developed and released from this repository.

# WittyReader: everything the old app does

What the Electron and web app did, at `e3c4fe7`, before the Rust app replaced it. The state is one of:
**done** (built, untested), **module** (the reader module does it, and the app shows it), **part** (some of it,
as said), **to do**, and **gone** (left out on purpose, as said).

## Your library

| Feature | What it does | State |
| --- | --- | --- |
| Add books | A button, Ctrl+O and a page to choose files | done |
| Drop | Files dropped anywhere on the window are added | done |
| Open with | A file handed over by the system opens straight away; several are added | done |
| File types | EPUB, PDF and CBZ | done |
| Continue reading | The book read last, with how far, at the top | done |
| Search | By title and author | done |
| Filter | Books, PDFs or comics | done |
| Sort | Recently read, recently added, title, author | done |
| Shelf | Books by series and by author | done |
| A book's page | Read or continue, export its notes, remove it, and its notes below | done |
| Covers and titles | From the file: EPUB metadata, a PDF's first page, ComicInfo.xml | module. With the SDK pinned now, a file added by itself has no cover, and a book from a folder has its file name and no author. The fix is in the SDK's host; tried with it, both are shelved alike |
| Made-up cover | A book without a cover gets one with its title | done: drawn from its title and author, in the colours of the look |
| No doubles | The same file added again is the same book | done: by what is in the file, so a copy, a renamed and a moved file are one book |
| Own copy | The app copied each file into its data folder | gone: files stay where they are, and folders can be added |
| Empty library | Says how to begin | done |

## Reading

| Feature | What it does | State |
| --- | --- | --- |
| EPUB | Pages by tapping the edges, arrows and keys; the middle opens the menus | done |
| PDF | Pages, read in pieces so a large file opens fast | part: a page at a time, and the module holds a file of up to 200 MB whole |
| Comics | A page at a time, from the side the comic is read from | done |
| Where you stopped | Every book opens where it was left | done |
| Contents | Jump to a chapter or a page | done |
| Search in a book | Finds words and goes to them | done |
| Highlights and notes | In colours, with words of your own | done in books. PDF words: built in the app, blocked (WittyPDF 6ca504d does not match SDK 90faabd) |
| Bookmarks | Mark a page and go back to it | done |
| Pen | Drawing on a page, with pressure | part: books and PDFs. Comics have none until the module says how large its pages are |
| Citations | Copy a quote with where it is from | done |
| Reading aloud | The system's voice reads the page | done in books: a sentence at a time, marked. PDFs: built, blocked like highlights |
| Dictionary | Looked a word up online, only when turned on | part: looks a word and its base form up on the device, never online. The app comes with no dictionary yet |
| Reader settings | Each module's own settings, in Settings | done: letters, margins and space between lines are set once for every module, and each module's own settings are there too |
| Finished | A book read to its end says so | done |
| Protected books | Refused, and it says why | module |
| Safe books | No script, form or address of a book is ever used | module |

## Notes

| Feature | What it does | State |
| --- | --- | --- |
| Every note | One page of the notes of every book | done |
| Filters | By book, type and colour, or only with a written note | done |
| Search | In quotes, notes and titles | done |
| Export | As Markdown, or a backup to import again | done: by chapter or page, what is filtered or one book |
| Import | Adds notes from another device to the same books, never twice | done |

## How it looks

| Feature | What it does | State |
| --- | --- | --- |
| Looks | 14 finishes of the app | done |
| Themes | 15 sets of colours, or the Look's own | done |
| Match this device | Dark or light, as the system is | done |
| Imported themes | A ZIP that sets variables only | done |
| First start | Asks which Look and theme | done |

## The app

| Feature | What it does | State |
| --- | --- | --- |
| One window | A second start hands its files to the first | done |
| Keyboard | Everything can be done with keys; Esc goes back | done |
| Screen readers | Everything has a name and a role | done |
| Links | Only web and mail links leave the app | done |
| Private | Nothing is uploaded unless a server is connected, and it works with no network | done |
| Connect to a server | Reads the books of a WittyMediaServer the person adds | done: by a code, with copies to read away from it and the place kept on both sides. Notes aren't sent to it. Tried on Windows against a real server: sign-in, lists, copies, place both ways, server away, sign-out |
| Installers | Windows setup, macOS disk image and ZIP, deb, rpm and AppImage | part: scripts for Windows setup, macOS disk image, deb, rpm, Arch and a tar.gz in place of the AppImage; no installer has been built. build.sh has run on Windows, except building the readers' pages |
| File associations | Offers to open EPUB, PDF and CBZ, and takes over nothing | done |
| Uninstallers | Ask whether to delete the books and notes too | done |
| On the web | The app as a web page that works offline | gone: the server's own pages read books in a browser |

## New in the Rust app

| Feature | What it does | State |
| --- | --- | --- |
| Folders | A folder is looked through, and new files in it appear on their own | done |
| Text size | The words of books, from 60 to 250 % | done |
| Zoom | PDFs and comics up to six times, by fingers, wheel or keys | done |
| Licences | Every part the app is made with, and its licence, in About | done |
| Layouts | One page, two, or scrolling | done |
| Page colours | Like the app, white, sepia, night, black, with brightness and warmth | done: a comic's art keeps its colours |
| Fit and side | A PDF or comic by page, width or height, from either side | done |
| Footnotes | Shown over the page | done: books |
| Time left | From the person's own reading pace | done |
| Undo and redo | Of bookmarks, highlights, notes and drawings, while the book is open | done |
| A moved book | Keeps its place and notes | done |
| Several servers | Up to eight | done: not yet tried with two servers |
| The book's own letters | A book's fonts | done: offered while the open book brings some; fonts an EPUB scrambles aren't read |

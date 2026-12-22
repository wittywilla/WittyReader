# WittyReader: everything the old app does

What the Electron and web app did, at `e3c4fe7`, before the Rust app replaced it. The state is one of:
**done** (built, untested), **module** (the reader module does it, and the app shows it), **part** (some of it,
as said), **to do**, and **gone** (left out on purpose, as said).

## Your library

| Feature | What it does | State |
| --- | --- | --- |
| Add books | A button, Ctrl+O and a page to choose files | to do |
| Drop | Files dropped anywhere on the window are added | to do |
| Open with | A file handed over by the system opens straight away; several are added | to do |
| File types | EPUB, PDF and CBZ | to do |
| Continue reading | The book read last, with how far, at the top | to do |
| Search | By title and author | to do |
| Filter | Books, PDFs or comics | to do |
| Sort | Recently read, recently added, title, author | to do |
| Shelf | Books by series and by author | to do |
| A book's page | Read or continue, export its notes, remove it, and its notes below | to do |
| Covers and titles | From the file: EPUB metadata, a PDF's first page, ComicInfo.xml | to do |
| Made-up cover | A book without a cover gets one with its title | to do |
| No doubles | The same file added again is the same book | to do |
| Own copy | The app copied each file into its data folder | gone: files stay where they are, and folders can be added |
| Empty library | Says how to begin | to do |

## Reading

| Feature | What it does | State |
| --- | --- | --- |
| EPUB | Pages by tapping the edges, arrows and keys; the middle opens the menus | to do |
| PDF | Pages, read in pieces so a large file opens fast | to do |
| Comics | A page at a time, from the side the comic is read from | to do |
| Where you stopped | Every book opens where it was left | to do |
| Contents | Jump to a chapter or a page | to do |
| Search in a book | Finds words and goes to them | to do |
| Highlights and notes | In colours, with words of your own | to do |
| Bookmarks | Mark a page and go back to it | to do |
| Pen | Drawing on a page, with pressure | to do |
| Citations | Copy a quote with where it is from | to do |
| Reading aloud | The system's voice reads the page | to do |
| Dictionary | Looks a word up online, only when turned on | to do |
| Reader settings | Each module's own settings, in Settings | to do |
| Finished | A book read to its end says so | to do |
| Protected books | Refused, and it says why | to do |
| Safe books | No script, form or address of a book is ever used | to do |

## Notes

| Feature | What it does | State |
| --- | --- | --- |
| Every note | One page of the notes of every book | to do |
| Filters | By book, type and colour, or only with a written note | to do |
| Search | In quotes, notes and titles | to do |
| Export | As Markdown, or a backup to import again | to do |
| Import | Adds notes from another device to the same books, never twice | to do |

## How it looks

| Feature | What it does | State |
| --- | --- | --- |
| Looks | 14 finishes of the app | to do |
| Themes | 15 sets of colours, or the Look's own | to do |
| Match this device | Dark or light, as the system is | to do |
| Imported themes | A ZIP that sets variables only | to do |
| First start | Asks which Look and theme | to do |

## The app

| Feature | What it does | State |
| --- | --- | --- |
| One window | A second start hands its files to the first | to do |
| Keyboard | Everything can be done with keys; Esc goes back | to do |
| Screen readers | Everything has a name and a role | to do |
| Links | Only web and mail links leave the app | to do |
| Private | Nothing is uploaded, and it works with no network | to do |
| Connect to a server | Reads the books of a WittyMediaServer the person adds | to do |
| Installers | Windows setup, macOS disk image and ZIP, deb, rpm and AppImage | to do |
| File associations | Offers to open EPUB, PDF and CBZ, and takes over nothing | to do |
| Uninstallers | Ask whether to delete the books and notes too | to do |
| On the web | The app as a web page that works offline | gone: the server's own pages read books in a browser |

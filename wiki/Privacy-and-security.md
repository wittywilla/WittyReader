# Privacy and security

- **Nothing is sent anywhere, unless you connect a server of your own.** There is no account, and the app needs no network. A link in a book opens in your browser, and only when you press it.
- **A book can't run anything.** Scripts and forms in books and PDFs are never run, and nothing in a book is loaded from the web.
- **Each reader is a program of its own.** It gets the files of your library and nothing else, so a broken file can't take the app with it.
- **Your server** gets what it needs to show you its books, and how far you are in them. The app never asks for your password: you approve a code at the server. The sign-in is in your system's store for secrets and goes only to the machine that proves it is your server, without encryption only on your own network. Your notes aren't sent.
- **Copies from your server** can be read for as long as it allows. They are deleted when it takes them back or you sign out.
- **Reading aloud** gives the words to your system's own voice. Some systems have voices that work online: choose another in **Settings → Reading aloud** if you don't want that.
- **Copy protection is never removed.** Such books are refused.
- **The log** (`reader.log` in [the app's folder](Installing-and-removing)) stays on your device. It can hold names of your files, so look at it before you share it.

Found a security problem? See [SECURITY.md](https://github.com/wittywilla/WittyReader/blob/HEAD/SECURITY.md).

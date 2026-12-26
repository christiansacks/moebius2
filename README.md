![Moebius Screenshot](docs/screenshot.png)
# Moebius²

Moebius² is the modern realisation of an ANSI Editor, with true colour support; for MacOS, Linux and Windows. The major feature that differentiates it from [PabloDraw](https://github.com/blocktronics/pablodraw) is the 'half-block' brush which allows editing in a style closer to Photoshop than a text editor, although you can still use the function and cursor keys to draw with, and you should find that most of the text editing features from PabloDraw are carried over to this editor. Feature requests and bug reports are welcome: please [log them](https://github.com/christiansacks/moebius2/issues) on the project's GitHub page.

Moebius² 2.x is a native rewrite of the Electron-based Moebius² 1.x: one small executable, no bundled browser. It reads and writes the same files and speaks the same collaboration protocol, so 1.x clients and servers keep working alongside it.

Looking for the Electron version? Moebius² 1.x is kept, unmaintained, at [christiansacks/moebius](https://github.com/christiansacks/moebius) (its last release is 1.6.1).

Questions, help and announcements: join the Moebius² room on Matrix, [#moebius:erb.pw](https://matrix.to/#/#moebius:erb.pw). Bugs and feature requests go on the [issue tracker](https://github.com/christiansacks/moebius2/issues).

## Download packages
Packaged binaries are available through GitHub [Releases](https://github.com/christiansacks/moebius2/releases): Linux (x86-64 and arm64), Windows (64-bit and 32-bit) and macOS (Apple Silicon and Intel).

## Building
```
git clone git@github.com:christiansacks/moebius2.git
cd moebius2

# the editor (a separate workspace)
(cd gui && cargo build --release)      # -> gui/target/release/moebius2

# the collaboration server and the command-line tool
cargo build --release                  # -> target/release/moebius2-server, target/release/moebius2-cli
```

Linux needs the usual windowing libraries (X11 or Wayland, and a Vulkan or OpenGL driver).

Command line options for the editor (`moebius2`):

* `<file>` open a file
* `--start-new` / `--start-open` skip the splash screen
* `--connect <server>` join a collaboration server (set `MOEBIUS_PASS` for the password)
* `--columns N` canvas width for new documents

## Moebius² Server
Moebius² features collaboration by multiple users on the same canvas through a server instance. Users connect to a server which allows them to draw and chat. The server will also create hourly backups.

To start a server:
```
./moebius2-server
```

This will start a server with default settings. In this case a password will not be set and any value entered in the Moebius² client will be accepted by the server. The server runs by default on port 8000, Moebius² clients can modify the port by entering the server as hostname:port

The following parameters can be set:

* `--file=filename.ans` load an initial ANSI file after the server starts
* `--pass=password` set a server password which clients need to provide to logon to the server
* `--server_port=8000` set the server port, defaults to 8000.
* `--columns=80` and `--rows=25` canvas size for a new file
* `--web` and `--web_port=80` run the webserver for external viewing (default port: 80). This enables live preview of the canvas, the preview and SAUCE information in a browser, the URL would be http://hostname.tld:web_port
* `--path=pathname` set a path for this server: users and webviewers would connect to hostname.tld/path
* `--backup_dir=dir` where the hourly backups go
* `--quiet=true/false` suppress console output after the server has been started

Run `moebius2-server --help` for the full list. The Discord webhook mirror and built-in TLS from the 1.x server are not supported; use a reverse proxy for TLS. A reverse proxy (nginx, Caddy, HAProxy) is also the place to limit the number of connections per address if the server is open to the internet.

## Command-line tool
`moebius2-cli` converts between ANSI, BIN, XBin, Ctrl-A, `.mob` and PNG / APNG, and prints file information:
```
moebius2-cli convert art.ans art.png
moebius2-cli info art.ans
```

## Development
Contributor notes, the crate layout and how the port is tested against the original JavaScript are in [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Acknowledgements
* Moebius was created by Andy Herbert; Moebius² continues it.
* Uses modified Google's Material Icons. https://fonts.google.com/icons
* Contains ANSI art by Alpha King (Blocktronics), Filth (Blocktronics) and burps (FUEL)
* Included fonts:
  * Topaz originally appeared in Amiga Workbench, courtesy of Commodore Int.
  * P0t-NOoDLE appears courtesy of Leo 'Nudel' Davidson
  * mO'sOul appears courtesy of Desoto/Mo'Soul

## License
Copyright 2022 Andy Herbert and 2026 Christian Sacks

Licensed under the [Apache License, version 2.0](LICENSE)

## Links
* Chat (Matrix): [#moebius:erb.pw](https://matrix.to/#/#moebius:erb.pw)
* Moebius homepage: [https://blocktronics.github.io/moebius/](https://blocktronics.github.io/moebius/)
* SAUCE: [http://www.acid.org/info/sauce/sauce.htm](http://www.acid.org/info/sauce/sauce.htm)
* How-to's
  * [Moebius² ANSImations](https://wiki.erb.pw/mw/index.php?title=Moebius²_Animations)
  * [Moebius² TheDraw Fonts](https://wiki.erb.pw/mw/index.php?title=Moebius²_TheDraw_Fonts)
  * [Moebius² Layers](https://wiki.erb.pw/mw/index.php?title=Moebius²_Layers)

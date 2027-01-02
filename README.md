# Umzug

![](src-tauri/icons/128x128.png)

Umzug copies all your files one to one from one cloud storage provider to
another: every folder, every file name, every modification date. It is a
Mac app for people who want to move house in the cloud without learning the
command line. Under the hood it uses [rclone](https://rclone.org), which
comes built in.

It is made for personal accounts, and for people who want to move their
files on their own, step by step. The main route is
**OneDrive → Nextcloud**; Nextcloud → Nextcloud and Nextcloud → OneDrive
follow.

**What Umzug promises:**

- Your source is only read. Umzug never deletes, moves or renames anything
  there.
- Nothing in the destination is overwritten or deleted unless you have seen
  it in the preview and agreed.
- Every copied file is checked: its size always, and a checksum where both
  providers offer the same one. At the end you get a report of what was
  copied, what was skipped and why, and what failed.
- You can stop at any time and carry on later, even after a crash, a
  restart or sleep. Files already copied are not copied again.
- Passwords and sign-in tokens are kept only in your macOS keychain.

**What Umzug does not do:** two-way sync, ongoing background backup,
deleting files at the source, copying sharing settings and permissions (at
most it lists them in the report), version history and the source’s bin,
email, calendars and photo libraries.

## Status

Version 0.1.2 is out. It covers the main route
OneDrive → Nextcloud and folders on your Mac. What comes next is in the
[issues](https://github.com/ma6/umzug/issues).

## Requirements

- A Mac with Apple Silicon (M1 or newer)
- macOS 13 Ventura or newer

- An account with each provider you copy from and to

Windows, Linux and Intel Macs are planned.

### Providers

| Provider | As source | As destination |
|---|---|---|
| OneDrive (personal Microsoft account) | available | planned next |
| Nextcloud (your own server or a provider) | planned next | available |
| A folder on your Mac | available | available |

OneDrive for work or school (Business, SharePoint) is not supported.
Google Drive and Dropbox may follow later; they would sign in the same way,
through rclone (see [How signing in works](#how-signing-in-works)).

**iCloud Drive** has no open interface for other apps. The only way is
through the iCloud Drive folder on your Mac, used as a folder on your Mac
(see [Add a folder on your Mac](#add-a-folder-on-your-mac)).

## Install

**With [Homebrew](https://brew.sh):**

```sh
brew install --cask ma6/tap/umzug
```

Umzug updates itself (see [Updates](#updates)), so `brew upgrade` leaves
it alone; `brew upgrade --cask --greedy umzug` updates it through Homebrew
instead. `brew uninstall --zap --cask umzug` also removes its settings and
data.

Umzug is not notarised by Apple. So that macOS does not block it after
every install and update, the cask removes the quarantine flag from
`Umzug.app`, and Umzug opens without asking. Homebrew shows this note
when installing.

**Or by hand:**

1. Download `Umzug_<version>_aarch64.dmg` from
   [Releases](https://github.com/ma6/umzug/releases/latest), or
   [build it yourself](#build-from-source).
2. Open the `.dmg` and drag Umzug into your Applications folder.

**First start without Homebrew:** Umzug is not notarised by Apple, so
macOS blocks it the first time you open it, also after an update. Click
**Done** in the warning, then open **System Settings → Privacy & Security**,
scroll down and click **Open Anyway** next to Umzug. Confirm with your
password.

### Updates

Umzug checks GitHub for a new version at launch, downloads it in the
background, checks its signature and installs it when you quit. A note at the
bottom of the sidebar says so; **Restart Now** installs it right away.
**What’s New** opens the release notes.

**Settings → Updates** has a switch for installing automatically, one for the
check at launch, and **Check Now**. With automatic installing off, the note
offers **Install** instead.
Umzug must be in a folder you may write to, such as Applications; if it
runs straight from the `.dmg`, drag it to Applications first.

## Getting started

<!-- How to use the app, one section per task. Use the English terms from
     docs/sprache.md and en.json exactly as they appear in the app. -->

Umzug leads you through a move in five steps, shown in the sidebar:
**Locations** (connect your accounts), **What goes where**, **Preview**,
**Copy** and **Report**. Each step says what to do next; you can go back to
an earlier step until copying starts. While Umzug copies, the earlier steps
stay closed: pause first to change something.

When you open Umzug again, it shows your last move above your locations:
**Continue** for a move that stopped before its end, or **Show Report**
for one that is done. **Start a new move** hides it.

### Connect OneDrive

1. In the main window, click **Connect OneDrive…**. Umzug first explains
   what comes next, then click **Continue to Microsoft**.
2. Your browser opens Microsoft’s sign-in. Sign in with your personal
   Microsoft account. Microsoft asks whether **rclone** may read your
   files: click **Accept** (see
   [How signing in works](#how-signing-in-works)). The browser shows
   “Signed in”; Umzug comes to the front and lists the account.

You never type your password into Umzug. Microsoft gives a sign-in token,
which goes straight into your macOS keychain. Umzug only asks to
**read** your files: even Microsoft would refuse if it tried to change,
move or delete anything in your OneDrive. You can revoke the access at
[account.live.com/consent/Manage](https://account.live.com/consent/Manage).
To sign in again, connect the same account once more; Umzug replaces the
old token. You can connect several OneDrive accounts.

Only personal Microsoft accounts work (Outlook.com, Hotmail, Live, or the
address you use for Microsoft 365 Family or Personal). An account of a
company, school or university (OneDrive for Business, SharePoint) is not
supported; Umzug says so after the sign-in.

#### How signing in works

Umzug copies with [rclone](https://rclone.org), which is built in. For
OneDrive, the sign-in also runs through rclone, using rclone’s own
registration with Microsoft. That is why Microsoft asks about “rclone” and
not about “Umzug”. What this means for you:

- rclone’s sign-in page runs on your own Mac
  (`http://127.0.0.1:53682`) while you sign in, and stops afterwards.
  Nothing goes to rclone’s makers or to any server of Umzug.
- Umzug asks only to read. Microsoft shows the same list of permissions
  you agree to.
- Microsoft counts all rclone users together. With very large moves,
  Microsoft may slow the copy down; Umzug then waits and goes on by itself.

### Connect a Nextcloud

1. In the main window, click **Connect a Nextcloud…**.
2. Type the address of your Nextcloud as you open it in your browser, for
   example `cloud.example.org`, and click **Continue**.
3. Your browser opens your Nextcloud. Sign in there and allow access for
   Umzug. Umzug continues by itself and lists the account.

You never type your password into Umzug. Nextcloud gives Umzug its own app
password, which goes straight into your macOS keychain. You can see and
revoke it in your Nextcloud under **Settings → Security → Devices &
sessions**. To sign in again, connect the same account once more; Umzug
replaces the old app password.

- The address must start with `https://` and have a valid certificate. A
  Nextcloud in your own network at home (for example `http://192.168.1.20`
  or `http://nas.local`) also works without encryption, after a warning.
- At some providers (Hetzner Storage Share, MagentaCLOUD) you cannot change
  the limits for large files and long uploads. Umzug says so under the
  account and checks before copying whether everything fits.

#### If you run your own Nextcloud

For whoever looks after the server. Umzug uploads through rclone, in
parts of 10 MiB; smaller files go in one piece. With these settings,
large moves go through:

- **Web server or proxy:** it must accept requests of at least 10 MiB,
  better more. For example nginx `client_max_body_size 512M;`, Apache
  `LimitRequestBody 0`. Raise read timeouts too, for example nginx
  `proxy_read_timeout 3600s;`: putting a large file together at the end
  takes a while.
- **PHP:** `upload_max_filesize` and `post_max_size` at least `16M`,
  `max_execution_time` and `max_input_time` generous, for example `3600`.
- **File names:** the file system must allow names of 255 bytes. Rules for
  forbidden names and characters (Nextcloud 30 and newer) Umzug reads by
  itself and shows in the preview.

If something does not fit, only the files concerned fail. The report lists
them with the reason; after changing the setting, start the move again and
Umzug copies only what is missing.

### Choose what goes where

1. Once you have at least two locations, click **Continue**.
2. Under **From**, choose the location and, with **Choose Folder…**, a
   folder in it. Without a folder, Umzug copies **Everything**.
3. Under **To**, choose the destination and where in it:
   - **Into a new folder** at its top level, for example “From OneDrive”
     (the default), so nothing gets mixed with what is already there.
   - **Straight into** the destination: your folders arrive 1:1 on the
     same level as in the source, next to what is already there. The
     preview shows what exists already; nothing is overwritten unless you
     choose so.
   - **Into a folder you choose.**
4. Click **Continue**. Umzug refuses a destination inside the folder being
   copied, and the other way round.

The steps of a move are listed in the sidebar; you can go back to an
earlier one at any time. Umzug remembers your choice for the next time.

### Look at the preview

Before anything is copied, Umzug lists both sides and shows how many files
there are, how much it will copy and how much space is free in the
destination. Files that are already there (same size and date) are
skipped. Then, for each kind of problem, you choose what happens; the
recommended choice is preselected:

- **Already in the destination, but different:** skip (recommended) or
  overwrite.
- **Characters the destination does not allow** (for example `: ? * " < >
  |` on many Nextclouds, or a space or dot at the end): use similar
  characters such as `：` (recommended), replace them with `_`, or do not
  copy.
- **Reserved names** such as `CON`, `aux.txt` or `.htaccess`: copy with an
  `_` after the name (recommended) or do not copy.
- **Names that are too long** (over 250 bytes on Nextcloud) and **symbolic
  links** are not copied; the preview lists them.

If there is not enough space, Umzug says how much is missing and does not
start. Nothing is copied before you click **Start Copying**.

### Copy

Umzug shows how far it is, how fast it goes and about how long it will
take. While it copies, your Mac does not fall asleep on its own; keep it
on and connected to the internet.

- **Pause** stops copying. **Continue Copying** goes on where it stopped:
  files that are already there are not copied again. Only a file that was
  in the middle of being copied starts again from the beginning.
- The same holds when the move is cut off: Umzug was quit or crashed, your
  Mac restarted or went to sleep. The next time you open Umzug, it offers
  to **Continue** the move. A check that was cut off reads only the files
  it has not read yet.
- If the connection drops, Umzug waits and tries again by itself.
- Files in the destination are never replaced unless you chose
  **overwrite** in the preview.
- Files that could not be copied (for example because they are larger than
  your provider allows, or the destination is full) are listed at the end.

Then Umzug checks each copied file against the original. You choose how
thoroughly in the preview:

- **Thorough** (recommended): size and checksum. When the two providers do
  not share a kind of checksum (OneDrive and Nextcloud), Umzug reads the
  copy in the destination once to compute it.
- **Quick:** size and date. Good when you start a move again.
- **Byte for byte:** reads both sides in full. Takes longest.

### Report

At the end, Umzug shows a report: how many files were copied and checked,
were already there, were skipped (with the reason) or could not be copied.
For every problem it says in plain words what happened and what to do,
for example “The destination has no space left. Make space, then start the
move again.”

Click **Save Report…** to keep it, for example in Documents. Umzug saves
two files with the same name:

- `Umzug-Bericht 2026-12-23.md`: the report to read: the problems first,
  then what was skipped and every file that was copied.
- `Umzug-Bericht 2026-12-23.csv`: every file in one row, for Numbers or
  Excel. Columns: source path, destination path, size in bytes, date
  changed (ISO 8601, UTC), status (`copied`, `existing`, `skipped`,
  `failed`, `differs`, `missing`, `unchecked`), reason, what to do, how it
  was checked, and rclone’s own error text for someone helping you.
  UTF-8, comma-separated.

Umzug also puts both files into the destination folder of the move, named
by the time the move ended (for example `Umzug-Bericht 2026-12-23 10-58.md`),
so the report stays with your files. It never replaces a file there.

The report contains the names of your files, but no passwords or sign-in
tokens. A copy of the latest report of each move stays in Umzug’s data
folder (`~/Library/Application Support/com.martin-gude.umzug/runs/`).

### Ask for help

If something is unclear, click **Share Report…** in the report. The share
menu of macOS opens (Mail, Messages, AirDrop …) with both report files, so
you can send them to someone who helps you. The report contains the names
of your files, but no passwords or sign-in tokens.

### Quit while copying

If you close the window or quit Umzug while it copies, Umzug asks first.
**Pause and Quit** pauses the move cleanly; the next time you open Umzug,
it offers to continue. **Keep Copying** goes on.

### Add a folder on your Mac

A folder on your Mac can be the source or the destination of a move. It is
also a safe way to try Umzug before you connect an account.

1. In the main window, under **Your locations**, click **Add a folder on
   your Mac…** and choose the folder.
2. The folder shows up in the list with its path. If you move or rename it
   in the Finder, Umzug says so; remove it and add it again.

**Remove…** only takes the folder off the list. The folder and its files
stay on your Mac.

If the folder is on your Desktop or in Documents or Downloads, macOS may
ask whether Umzug may access it. Allow it, or Umzug cannot read the files.

**iCloud Drive:** choose the iCloud Drive folder (or a folder in it). First
turn off **Optimise Mac Storage** (System Settings › your name › iCloud ›
iCloud Drive) and wait until all files are downloaded. Otherwise each file
has to be downloaded during the move, which is slow and may fail.

## Privacy

- Umzug has no server, no account and no telemetry. Your files go
  straight from one provider through your Mac to the other.
- Passwords and sign-in tokens are stored only in your macOS keychain:
  never in files, logs, reports or command lines. Reports contain the
  names of your files, nothing else about your accounts. A copy goes into
  the destination folder, so your destination provider stores it too. There is no rclone
  configuration file at all; while Umzug runs, the built-in rclone keeps
  your accounts in memory only. When a provider renews your sign-in, the
  new token goes back to the keychain.
- Umzug talks only to the providers you connect and, for updates, to
  GitHub. To connect a Nextcloud, it asks your Nextcloud who you are, how
  much space you have and which file names it allows. To connect OneDrive,
  you sign in at Microsoft in your browser through rclone’s registration,
  which sends you back to the built-in rclone on your own Mac
  (`http://localhost:53682`); Umzug then asks Microsoft for your name,
  address and which OneDrive it is.
- At launch, it asks GitHub whether there is a new version
  (`latest.json` of the newest release) and downloads it. Nothing about you is
  sent. Turn it off under **Settings → Updates**. Updates are signed; Umzug installs only
  what its built-in key accepts.

## Good to know

**What does not come along from OneDrive?** Umzug names everything it
leaves out in the preview and the report, with what to do:

- **OneNote notebooks:** OneDrive does not hand them out as files. Export
  them in OneNote, or leave them in OneDrive.
- **Your Personal Vault:** it is locked, Umzug cannot read it. Download
  the files in it on onedrive.com and put them into your destination
  yourself.
- **Folders someone shared with you** and that you added to “My files”:
  Umzug copies them unless you choose **Leave out** in the preview. A few
  of them OneDrive does not hand out; Umzug names those.
- **What others only shared with you** (“Shared”) is not copied. Add it to
  “My files” on onedrive.com first if it should come along.

**Which languages?** Umzug is in English and German. It follows your
system language and light or dark mode, unless you choose otherwise under
**Settings → Appearance**.

## Limits

- One move at a time, in one direction. What changes in the source later
  comes along only when you start the move again; files already there are
  skipped.
- Not copied: sharing settings, version history, the bin, symbolic links
  and names over 250 bytes (the preview lists them). Empty folders are
  copied.
- Files larger than your destination allows, or that no longer fit, fail;
  the report lists them.
- Only personal Microsoft accounts, only Macs with Apple Silicon.
- OneDrive has so far been tested with recorded answers from Microsoft,
  not yet in many real moves. Your OneDrive is only read, so nothing there
  can be lost; check the report at the end.

## Build from source

You need the Xcode Command Line Tools, Rust (stable), Go and Node.js 22 or
newer. Then:

```sh
npm install
scripts/build-rclone.sh       # builds the included rclone from source
scripts/dev.sh                # starts the app as "Umzug (dev)"
```

`npm run tauri build` creates `Umzug.app` and a `.dmg` in
`src-tauri/target/release/bundle/`; details in [docs/build.md](docs/build.md)
(in German). Tests and the code structure are in
[docs/entwicklung.md](docs/entwicklung.md) (in German).

## Contributing

Please don't, and use it freely anyway: there is no support and pull
requests are not accepted. Why, and what to know when you fork it, is in
[CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

[MIT](LICENSE). Licences of all included software:
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md), and in the app under
**Umzug → About Umzug**.

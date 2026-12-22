# Muster

![](src-tauri/icons/128x128.png)

<!-- Two or three sentences: what Muster does, for whom, and what it
     deliberately does not do. -->

## Status

Version 0.1.0 is in the works. What comes next is in the
[issues](https://github.com/ma6/muster/issues).

## Requirements

- A Mac with Apple Silicon (M1 or newer)
- macOS 13 Ventura or newer

Windows, Linux and Intel Macs are planned.

## Install

**With [Homebrew](https://brew.sh):**

```sh
brew install --cask ma6/tap/muster
```

Muster updates itself (see [Updates](#updates)), so `brew upgrade` leaves
it alone; `brew upgrade --cask --greedy muster` updates it through Homebrew
instead. `brew uninstall --zap --cask muster` also removes its settings and
data.

Muster is not notarised by Apple. So that macOS does not block it after
every install and update, the cask removes the quarantine flag from
`Muster.app`, and Muster opens without asking. Homebrew shows this note
when installing.

**Or by hand:**

1. Download `Muster_<version>_aarch64.dmg` from
   [Releases](https://github.com/ma6/muster/releases/latest), or
   [build it yourself](#build-from-source).
2. Open the `.dmg` and drag Muster into your Applications folder.

**First start without Homebrew:** Muster is not notarised by Apple, so
macOS blocks it the first time you open it, also after an update. Click
**Done** in the warning, then open **System Settings → Privacy & Security**,
scroll down and click **Open Anyway** next to Muster. Confirm with your
password.

### Updates

Muster checks GitHub for a new version at launch. If there is one, a note
at the bottom of the sidebar says so: **Install** downloads it, checks its
signature, replaces the app and starts it again. **What’s New** opens the
release notes.

**Settings → Updates** turns the check at launch off and has **Check Now**.
Muster must be in a folder you may write to, such as Applications; if it
runs straight from the `.dmg`, drag it to Applications first.

## Getting started

<!-- How to use the app, one section per task. Use the English terms from
     docs/sprache.md and en.json exactly as they appear in the app. -->

## Privacy

- Your data stays on your Mac. Muster has no server, no account and no
  telemetry.
- At launch, it asks GitHub whether there is a new version
  (`latest.json` of the newest release). Nothing about you is sent. Turn it
  off under **Settings → Updates**. Updates are signed; Muster installs only
  what its built-in key accepts.

## Good to know

**Which languages?** Muster is in English and German. It follows your
system language and light or dark mode, unless you choose otherwise under
**Settings → Appearance**.

## Build from source

You need the Xcode Command Line Tools, Rust (stable) and Node.js 22 or
newer. Then:

```sh
npm install
scripts/dev.sh                # starts the app as "Muster (dev)"
```

`npm run tauri build` creates `Muster.app` and a `.dmg` in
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
**Muster → About Muster**.

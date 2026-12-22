#!/usr/bin/env bash
# Starts the app in development as "<Name> (dev)", so it is never mistaken
# for the installed app running next to it (window title, Dock, ⌘-Tab).
#
#   scripts/dev.sh [more arguments for tauri dev]
#
# --config replaces the windows array as a whole, so the main window is
# taken from tauri.conf.json and the platform file and only renamed here.
# To stop the dev build, find it by its path (target/debug/<slug>), never
# by name: `pgrep -x <slug>` also finds the installed app.
set -euo pipefail
cd "$(dirname "$0")/.."

overlay="$(node -e '
  const fs = require("fs");
  const read = (p) => (fs.existsSync(p) ? JSON.parse(fs.readFileSync(p, "utf8")) : {});
  const base = read("src-tauri/tauri.conf.json");
  const os = { darwin: "macos", win32: "windows", linux: "linux" }[process.platform];
  const platform = read(`src-tauri/tauri.${os}.conf.json`);
  const windows = platform.app?.windows ?? base.app.windows;
  const name = `${base.productName} (dev)`;
  const renamed = windows.map((w) => (w.label === "main" ? { ...w, title: name } : w));
  process.stdout.write(JSON.stringify({ productName: name, app: { windows: renamed } }));
')"
exec npm run tauri dev -- --config "$overlay" "$@"

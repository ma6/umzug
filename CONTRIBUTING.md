# Contributing

Short version: **please don't, and use it freely anyway.**

## There is no support

Muster is MIT licensed. Use it, change it, ship it, sell what you build
with it — keep the notice and you are done. Nothing is owed in return, and
nothing is owed to you: no support, no answers, no fixes on a schedule, no
compatibility promise to anybody who is not paying for one.

That is not unfriendliness. A tool that quietly acquires obligations to
strangers stops being maintainable by one person, and this one is
maintained by one person on purpose.

## The issues are working notes

Every requirement here becomes a GitHub Issue before it is built, because a
commit records what changed and only a ticket records what was asked for.
Those issues are the maintainer's own thread, not a queue.

You can read them, but only collaborators can open one. That is not a
judgement of what you would write — it is that triaging is the work this
project is not taking on. If something here is wrong, you have the source
and the licence to fix it in your own copy, which is faster than waiting
anyway.

## Pull requests are switched off

Not a review-quality question. Accepting a contribution means keeping a
second person's reasoning alive in a repository built on the premise that
reasoning is written down and stays true — the plans in `docs/plaene/`, the
tickets every commit points to, the docs updated in the same commit. That is
the cost, and it is not one this project is set up to carry.

## If you are forking it

Good — that is what the licence is for. Things worth knowing before you do:

- **Change the identifier.** `com.martin-gude.muster` in
  `src-tauri/tauri.conf.json` decides where settings and data live. Keep it
  and your build shares them with Muster.
- **Change the update key.** `plugins.updater.pubkey` and the endpoint in
  `tauri.conf.json` point to this project's releases.
- **Regenerate the notices.** After changing dependencies, run
  `scripts/make-notices.sh`; `THIRD_PARTY_NOTICES.md` ships inside the app.
  `scripts/check-licenses.sh` checks every dependency against MIT.
- **The app is not notarised.** Your users will meet the same "Open
  Anyway" step unless you sign with your own Developer ID.

Setup, build and structure are in `docs/entwicklung.md` and `docs/build.md`,
the process and commit format in `docs/workflow.md`, the rules for texts in
the app in `docs/sprache.md` (all in German).

## Security

If you find something with security consequences, report it privately:
**Security → Report a vulnerability** on the repository page (see
[SECURITY.md](SECURITY.md)). See "no support" for what that does and does
not promise.

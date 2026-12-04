# AGENTS.md

Rules for AI coding agents (Claude Code, Codex, Gemini, Copilot and the like) working on
Axolot. People: [CONTRIBUTING.md](CONTRIBUTING.md) is your guide, but everything here applies to
you too.

Knowledge that the code doesn't show (decisions, gotchas, how a release is made) is in
[`.memory/`](.memory/README.md). Read its index before a change that isn't trivial, and add to it
when you learn something the next agent will need.

## The project

Axolot plays PS5, PS4 and Xbox games on a PC through Remote Play, and has a viewer for any
console plugged into a capture card. It runs on Windows (x64 and ARM64) and Linux. It is a
modified version of [chiaki-rust](https://github.com/muentzee/chiaki-rust) under the
[GNU AGPL v3](LICENSE) (`AGPL-3.0-only`). It is written in Rust (stable, see
`rust-toolchain.toml`), and its interface uses a copy of gpui in `vendor/gpui`.

| Path | What it holds |
|---|---|
| `crates/chiaki-app` | the `axolot` executable: startup and the command line |
| `crates/chiaki-ui` | the interface: pages, dialogs, the stream window, the capture mode |
| `crates/chiaki-core`, `chiaki-remote`, `chiaki-media`, `chiaki-render`, `chiaki-input` | Remote Play from chiaki-rust: protocol, video and audio, drawing, controllers |
| `crates/chiaki-settings` | `settings.ini`, profiles, and saved secrets (DPAPI on Windows, the desktop keyring on Linux) |
| `crates/chiaki-i18n` | translations: `locales/` (7 complete languages) and `locales-borrador/` (33 drafts) |
| `crates/chiaki-captura` | the capture-card viewer, its recording and its clips |
| `crates/chiaki-xbox` | Xbox Remote Play and the Microsoft account |
| `crates/chiaki-plus` | extras: OBS clips, Discord, PS-WRAP import, the vertical (TikTok) version |
| `crates/chiaki-nvidia`, `chiaki-amf`, `chiaki-escalado`, `chiaki-equipo` | GPU features: picture upscaling, frame generation, what this PC can do |
| `crates/chiaki-extensiones*`, `extension-sdk` | extensions: packages without code, and WebAssembly components |
| `crates/axolot-setup`, `axolot-msi-ca` | the Windows installer (`.exe`) and the `.msi` custom action |
| `packaging/` | Windows licenses and Linux packages (deb, rpm, Arch, Flatpak, AppImage, Nix) |
| `docs/` | guides in the repo; `docs/releases/<version>.md` holds each release's notes |

The user documentation site (linked from the README) lives in a separate repository.

## Before you change anything

- **Ask before big changes.** A new feature, a new dependency, or a change to how saved data
  looks is the maintainer's decision. Fixes and the task you were given are yours.
- **Look first.** Search the code, the issues and `.memory/` for something that already does it.
  Reuse it instead of writing a second one.
- **Stay in scope.** Do what was asked. Write down other problems you find; don't fix them on
  the side.
- **Upstream files stay close to upstream.** Much of the code comes from chiaki-rust as it is.
  Put new things in their own module or crate when you can. Mark additions to upstream code
  with an `// Extra:` comment. Don't reformat or rename upstream code.

## Writing code

- **Language.** Identifiers are mostly Spanish, from the project's history: keep the names
  already used around your change. New comments, docs, logs and commit messages are in English.
  User-facing text goes through translations, never a literal string.
- **Formatting.** Run `rustfmt --edition 2021` only on files you create, or on files that are
  already formatted. Keep each file's line endings: many `.rs` and locale files are CRLF, and
  Linux scripts are LF (see `.gitattributes`).
- **Texts.** Every UI text uses `t!("section.key")`. A new key goes into all 40 locales, in both
  `locales/` and `locales-borrador/`: `t!` doesn't check keys when compiling, so a missing key
  shows up raw. See [`.memory/i18n.md`](.memory/i18n.md) for French spaces, right-to-left
  languages and the coverage test.
- **Settings.** A new setting gets a `KEY_*` constant and a getter and setter in
  `chiaki-settings`. If it can hold anything personal, add it to the personal-keys list
  (`es_personal`).
- **Dependencies.** Check the maintenance, documentation and license of a new crate or GitHub
  Action in its own repository. It must be compatible with AGPL-3.0-only. Prefer a release that
  is at least two weeks old. Pin each Action to a full commit SHA, with the version in a comment.
  Say in the commit why the dependency is needed.
- **Other projects' code.** Don't copy code unless its license allows it and the maintainer
  agreed. Credit the source. Write comparisons with chiaki-rust or other clients in neutral
  terms, with the method and the numbers. Never present Axolot as "better than" them.

## Checks

Use your own `CARGO_TARGET_DIR` when several agents build at once, and check that there is free
disk space before a release build (it needs tens of GB).

```
cargo build -p chiaki-app
cargo test -p <crates you touched>
cargo clippy -p <crates you touched> --all-targets
rustfmt --edition 2021 --check <files you created>
```

- Tests that decode video need FFmpeg 7.1 (shared build) and Opus. Point `CHIAKI_FFMPEG_DIR`
  and `CHIAKI_OPUS_DIR` at the folders that hold them.
- Report the warnings you added. Warnings that were already there aren't yours to fix in the
  same commit.
- Layout bugs in the interface can be tested with `#[gpui::test]` and `debug_bounds`. See
  [`.memory/gpui.md`](.memory/gpui.md).

### What tests and agents must never do

- Open a visible window, play a sound, move or lock the mouse cursor (`ClipCursor`), or bind a
  socket to `0.0.0.0`. To see the interface, use the capture mode (`AXOLOT_CAPTURA`, debug
  builds only). It draws the window off screen with made-up settings.
- Talk to a real console, a PSN or Microsoft account, or a real keyring. Linux tests run with
  `AXOLOT_SIN_LLAVERO=1`.
- Read, print or log secrets: PSN and Microsoft/Xbox tokens, registration keys (`regist`,
  `rp_key`), PINs, OBS stream keys, signing keys, `settings.ini`, or the `data/` folder of an
  installed copy. Filter logs you share for tokens, keys, emails, gamertags and account IDs.
- Start games, launchers or streams on someone's PC, or install anything there without being
  asked.

## Privacy

Nothing personal goes into the repository, a commit, an issue, a log or a test fixture: no real
names or emails (use GitHub `noreply` addresses), no home-folder paths, no console names,
gamertags, account or Steam IDs, no IP or MAC addresses of real devices. Use made-up values like
`PS5-123`, `192.168.1.0/24` or `C:\Users\example`.

## Commits

- **One topic per commit.** A fix and an unrelated cleanup are two commits.
- **Title:** `Area: what changed`, in English, in plain words, with no period at the end, about
  72 characters at most. The area is a feature or a file people know:
  - `Clips: no invisible click area under the clip cards`
  - `Capture viewer: retro filters, picture shape and deinterlacing`
  - `CI (Linux): build the Nix package on x86_64 and aarch64`
  - `instalar.sh: offer the ufw rule for console discovery, opt-in only`
  - `Version 1.0.3` (only in a version commit)
- **Body:** say what changed and why, in short paragraphs or `-` lists, wrapped at about 100
  columns. Say how it was tested and what wasn't tested. Name new dependencies with their
  version and license.
- **Trailer:** an AI agent ends the message with one `Co-Authored-By:` line for its model, for
  example `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Don't add session links,
  "Generated with" lines or other trailers.
- **Never commit** secrets, `settings.ini`, logs, build output, screenshots that show real
  accounts or consoles, or files over a few MB without asking.
- Don't skip hooks (`--no-verify`) and don't bypass signing.

## Branches, pushes and releases

- Work on the branch you were given. Run `git fetch` before you push: a collaborator may have
  pushed. If the branch moved, rebase or merge onto it; never overwrite it.
- **Never force-push**, rewrite published history, or delete branches or tags.
- **Never create tags or releases.** Version numbers and releases are the maintainer's call.
  When asked to prepare one, follow [`.memory/release-process.md`](.memory/release-process.md).
- Don't run `git stash`, `git checkout` or `git reset` in a worktree that belongs to another
  agent or to a person.
- Pull requests use [the template](.github/pull_request_template.md) and are written in English
  or Spanish.

## Consoles and accounts

- PS5 and PS4: local network only.
- Xbox: never buy, delete, or change account or console settings.
- PS3: through a capture card only. Remote Play for PS3 is out of scope.

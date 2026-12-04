# Project memory

What an agent (or a new contributor) needs to know about Axolot and can't read in the code:
decisions, gotchas, and the steps of processes like a release. The rules for agents are in
[AGENTS.md](../AGENTS.md).

## Index

- [release-process.md](release-process.md): how a version is prepared, tagged and published,
  and what happens after.
- [i18n.md](i18n.md): the 40 languages, drafts, coverage, French spaces, right-to-left text,
  release notes in the app.
- [gpui.md](gpui.md): interface gotchas, layout tests and the capture mode.
- [windows.md](windows.md): building on Windows, the bundled runtime files, the installer.
- [linux.md](linux.md): Linux packages, the keyring, smoke tests and what was tested where.
- [online-services.md](online-services.md): limits and rules of the web services Axolot calls.
- [lessons.md](lessons.md): mistakes that cost time once, so they don't again.

## How to write a memory

- One topic per file, in English. Put the fact first, then why it matters, then how to apply it.
- Write dates in full (`2026-12-02`), never "yesterday" or "last week".
- Before adding a file, check whether one already covers the topic, and update that one.
  Delete what turns out to be wrong.
- Don't repeat what the code, `git log` or `docs/` already say: link to them.
- **Nothing personal:** no names, emails, home-folder paths, console names, account IDs, IP
  addresses or tokens. This folder is public.
- Add every new file to the index above.

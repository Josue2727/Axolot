# Lessons

Mistakes that cost time once.

- **Line endings:** many `.rs` files and locale TOML files are CRLF, while Linux files are LF
  (`.gitattributes`). A script that edits them must read the bytes, keep the ending it found,
  and write the same ending back. Otherwise the diff covers the whole file.
- **Backslashes in shell heredocs:** writing a Python or other script through a bash heredoc can
  turn `\n` and `\t` inside string literals into real characters. Write the script to a file
  with an editor or file tool, then run it.
- **`rustfmt --check` on a `mod.rs`** also checks its submodules, so old differences show up in
  files you didn't touch. Pass only the files you created.
- **`t!` with a missing key** doesn't fail to compile; the raw key appears on screen. Add new
  keys to all 40 locales in the same commit (see [i18n.md](i18n.md)).
- **Tags are forever:** see [release-process.md](release-process.md). Validate on a manual
  release run before pushing a tag.
- **Measure before fixing a layout bug.** The "clips open when clicking empty space" report was
  a card stretched to about 550 px tall. A `debug_bounds` test found it at once; guessing from
  the code didn't.
- **Documentation fixer scripts** (French spaces in the docs repository) rewrite every file they
  match. Run them only on the files you changed, and look at the diff.

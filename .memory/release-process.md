# Release process

Only the maintainer decides a version number and creates a tag. An agent may prepare the
version commit when it is asked to.

## Rules

- **Tags have no `v`:** `1.0.2`, not `v1.0.2`. This has been the rule since 2026-12-02; the old
  `v1.0.0` was deleted. `release.yml` only reacts to tags like `[0-9]+.[0-9]+.[0-9]+`.
- **A tag can never be reused.** GitHub releases are immutable. Once a tag is pushed, that
  version number is spent, even if its build fails and the release is never published. That is
  why there is no 1.0.1: its tag exists, but a check stopped its build, and the fix shipped as
  1.0.2. So check everything before tagging.
- Releases are marked **beta**.

## The version commit (`Version X.Y.Z`)

1. `Cargo.toml`: `[workspace.package] version`, then `cargo update -w` so `Cargo.lock` follows.
2. `crates/axolot-setup/build.rs`: the manifest's `assemblyIdentity version="X.Y.Z.0"`.
3. `.github/ISSUE_TEMPLATE/bug_report.yml`: the version placeholder.
4. `README.md` and `README.es.md`: the version badge, and the file names in the download
   instructions (`axolot-setup-X.Y.Z.exe`, `.deb`, `.rpm`…).
5. `packaging/linux/PKGBUILD`: `pkgver`.
6. `packaging/linux/io.github.Josue2727.Axolot.metainfo.xml`: a new `<release>` at the top, with
   its date, link and a one-paragraph description. `release.yml` stops if it's missing.
7. `docs/releases/X.Y.Z.md`: the release notes, English first and then Spanish, in the same
   shape as the previous ones: summary, "What's new" by area, "Known issues", how to update,
   license and FFmpeg credits, the non-affiliation line. `release.yml` stops if the file is
   missing.
8. Release notes inside the app: add `X.Y.Z` at the front of `VERSIONES` in
   `crates/chiaki-ui/src/novedades.rs`, and add the key `vX_Y_Z` to `novedades.toml` in all 40
   locales (see [i18n.md](i18n.md)). A test fails if the current version has no notes in some
   language.
9. The documentation site (separate repository): add an `## X.Y.Z` section to
   `about/releases.mdx` in all 40 languages. The app's "See what's new" link points to its
   anchor.

## Tagging and publishing

1. Push the version commit and wait until every workflow on it is green (CI, Linux, Linux
   packages, Flatpak, Windows ARM64). A release build can also be run by hand on the commit
   (Actions → Release → Run workflow): it builds everything without touching Releases.
2. Create the tag on that exact commit of the public `main` and push it. `release.yml` builds
   Windows x64 and ARM64 (zip, `.exe`, `.msi`) and calls `linux-packages.yml` and `flatpak.yml`.
   It makes a **draft** release whose notes come from `scripts/release-notes.py`: a download
   table built from the files that really exist, followed by `docs/releases/X.Y.Z.md`.
3. Check the draft: every file is there, `SHA256SUMS.txt` matches, and the notes look right.
   Then publish it as **Latest**.

## After publishing

- **pacman repository** (`Josue2727/pacman-axolot`): its `update.yml` picks up a new release by
  itself every six hours. Run it by hand for an immediate update.
- **Scoop** (`Josue2727/scoop-axolot`): Excavator updates the manifest by itself.
- **winget**: the first manifest is a pull request in `microsoft/winget-pkgs`. Later versions
  need a new manifest there.
- **AUR, Copr, Flathub:** not set up yet.
- The installed app finds the update by itself through the updater (`.exe` and `.msi`).

## Lessons

- 1.0.1 died at "No VC++ runtime needed" because `opus.dll` still imported `VCRUNTIME140.dll`
  (see [windows.md](windows.md)). The release checks imports on purpose: don't remove that
  check to get a build through.
- Flatpak runs on a push get cancelled when `release.yml` calls `flatpak.yml` for the same ref,
  because they share a concurrency group. A cancelled Flatpak run there is not a failure.

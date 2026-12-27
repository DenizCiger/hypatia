# Working on Hypatia

Reports, tests, texts and code are welcome, in English or German. Code and the documents for developers are in English. Everything for those who use Hypatia is in German: the program, the README, DIFFERENCES.md, KEYMAP.md, the changelog, SECURITY.md and the forms for issues.

*Kurz auf Deutsch: Fehler meldest du über [Issues](https://github.com/DenizCiger/hypatia/issues/new/choose), gern auf Deutsch. Dafür brauchst du von dem hier nichts zu lesen.*

## The clean-room rule
Hypatia does what Mathcad Prime does, but it is made without anything from Mathcad. That is what allows it to be public, so there are no exceptions.

**You may use**
- what you see when you use Mathcad as everybody does: type something, look at the result, save, and read the `.mcdx` file you made yourself
- what PTC publishes for everybody: help pages, lists of shortcuts. Take the facts, not the sentences
- books and papers on mathematics, for a method. Name them in the code

**You may not**
- decompile, disassemble or debug Mathcad, or look into its DLLs and other program files
- bring in anything of it: code, fonts, icons, pictures, texts, templates, example worksheets, pictures of its window
- bring in tasks or worksheets of teachers, books or other people. Think of your own task with your own numbers, like those in [examples](examples/README.md)
- copy code from programs whose licence does not fit GPL-3.0, see [LICENCES.md](docs/LICENCES.md)

If you have seen Mathcad's source or worked on it, please do not write code for Hypatia. If you try something out in Mathcad, use a copy you have a licence for; whether its terms allow
what you do is for you to check.

You answer for what you send in, also if a tool wrote it for you: it has to be yours to give, under the licence of the project, GPL-3.0.

## Start
Install what the [README](README.md#installieren) says for your system, FriCAS too. In addition the tests need `libwayland-client` (Ubuntu: `sudo apt install libwayland-client0`; Arch has it already). Then, in the folder `hypatia`:

```sh
cargo run -p hypatia                              # the program; the first time takes some minutes
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```
The last three are what CI checks. Without FriCAS some tests fail and others are skipped, so have it installed.

On Windows (in Git Bash) and macOS there is no package of FriCAS to install. `packaging/windows/bundle fricas DIR` or `packaging/macos/bundle fricas DIR` fetches the one Hypatia is
delivered with; then `export HYPATIA_FRICAS=DIR`, an absolute path. The same scripts without words make the downloads after `cargo build --release --locked -p hypatia`.

If a Rust newer than ours makes clippy complain about code you did not touch, say so and leave it, or put it right in a commit of its own. The oldest Rust that works is `rust-version` in `Cargo.toml`; CI tries it, too.

To read first: [PLAN.md](docs/PLAN.md) shows which crate does what, and what is decided; [DIFFERENCES.md](docs/DIFFERENCES.md) is what is meant to be different from Mathcad; [KEYMAP.md](docs/KEYMAP.md) has the keys.

## Testing without Mathcad
**You do not need Mathcad.** Many tests in the code hold what Mathcad does, as observed, and [examples](examples/README.md) has whole worksheets with every result; `cargo test` compares Hypatia with them.

**Never change such an answer to make a test pass.** If your change breaks one, the change is wrong, or DIFFERENCES.md has to say why Hypatia does something else.

The maintainer has more of it, which is not published: more than 10,000 formulas and typed keys with what Mathcad made of them, and notes. A comment like "recordings, set 23" names a place in these notes.
Their tests (`recorded.rs` and two in the window) say "no recordings: skipped" with you. The maintainer runs them before a pull request is merged and tells you
which formulas came out differently, so that you can work on them.

Ways to look at something:
```sh
cargo run -p hypatia -- --png out.png examples/kanal.mcdx     # a sheet as a picture, without a window
cargo test -p hypatia-cas --test sheets                       # one group of tests
```

**If only Mathcad can answer your question**, write it into the issue or pull request: which keys, and what you want to know. Somebody who has Mathcad looks it up, and the answer becomes a test.

**If you have Mathcad**, such an answer is as valuable as code. Type the keys into an empty sheet and write down what you see; say which version and language it is.

## What fits
Until the beta is over, first of all: crashes, hangs, lost work, wrong results, trouble with installing, and what gets in the way of ordinary school work. For something large (units, programs,
solve blocks, another kind of plot) open an issue before you begin, so that no work is for nothing.

Where Mathcad and good taste disagree, Mathcad wins: who practises here must find the same there. The exceptions are in DIFFERENCES.md.

## A pull request
- One thing at a time, with a test that fails without it.
- The code explains itself; a comment says why, not what. No `unsafe`.
- Words in the window are those of Mathcad's German menus where there is one. A key goes into KEYMAP.md as well.
- Something users notice gets a line in [CHANGELOG.md](CHANGELOG.md), at the top under "Noch nicht veröffentlicht" (add the heading if it is not there), and what is different from Mathcad one in DIFFERENCES.md.
- A new library only if it saves a lot. After every change of `Cargo.lock` run `tools/licences/collect` (Python 3) and commit what it writes; it stops at a licence that does not fit.
- A new font, picture or table of numbers: say where it is from, in LICENCES.md or beside it.

A hole in security is not for an issue or pull request: [SECURITY.md](SECURITY.md).

## A new version
For the maintainer.
1. The new number in `Cargo.toml` (`[workspace.package]`) and `packaging/PKGBUILD`, and `cargo check`, which writes it into `Cargo.lock`. In `CHANGELOG.md` "Noch nicht veröffentlicht" becomes the number with the day. A test fails if the three are not the same.
2. `cargo test --workspace`, clippy, `tools/licences/collect --check`, and the full comparison with Mathcad (`lab/`, not published); CI green.
3. Commit, tag `v` with the number, push both. `release.yml` builds the downloads for Windows and Mac and makes a draft of the release from them and `packaging/release.md`.
   Try the files, then publish the draft on GitHub.

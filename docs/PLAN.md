# Hypatia: plan

A native math worksheet for Linux, Windows and macOS that handles like Mathcad Prime 11 (German). Exams are often written in Mathcad itself, so who
practises here must find the same keys, the same cursor and the same results there; looks only have to be similar.

## How the work goes
- One step at a time. A step is done only when **everything** in it is done and its **Gate** passes; then it is ticked and gets a line in the log.
- What Mathcad does is recorded, not guessed. Every recording becomes a test. The recordings themselves are the maintainer's and not published ([CONTRIBUTING.md](../CONTRIBUTING.md#testing-without-mathcad)); the program and its tests do not need them.
- What stays different goes into [DIFFERENCES.md](DIFFERENCES.md), in words a user understands.
- Until the beta only crashes, hangs, lost work, wrong results and what gets in the way of ordinary school work are fixed. Any other difference gets
  one line in the list: no new recording series for it, no new parts of the plan.
- Gate of every step that touches the program: tests and clippy clean, the full comparison with Mathcad (by the maintainer) without new differences, pictures of both programs looked at.

## Decisions
| Topic | Decision | Why |
|---|---|---|
| Keys | The desktop's active layout, read from Wayland or X11; a shortcut is the key that types its sign ([KEYMAP.md](KEYMAP.md)) | Decided 2026-12-27: people type on their own keyboard, and other tables of shortcuts can follow. Before, keys counted by their place on an Austrian keyboard |
| Files | Read **and** write `.mcdx` as the native format | Worksheets go back and forth between both programs |
| File dialog | `rfd`: the desktop's own through the portal, else `zenity` | Small, no GTK in the build |
| GUI | iced, the worksheet as one custom widget | Its key events carry the logical key, the physical key and the text |
| Symbolics | FriCAS as a subprocess, behind a trait | Free, packaged by distributions, and an Axiom fork: worksheets name `axiom` as their symbolic engine |
| Numerics | f64, own code | Results must match the digits Mathcad stores |
| Fonts | DejaVu Math TeX Gyre (has a MATH table); texts in Noto Sans, with the letter widths of Tahoma | Mathcad's fonts are not free |
| Language | German first, also in what users read (README, lists, changelog, forms); documents for developers in English | Same words as in Mathcad's German menus |
| Look | Our own; but tabs, groups and their order correspond | Things are found by habit, without copying the looks |
| Clean room | Own worksheets, the public documentation and observed behaviour only. No decompiling, no DLLs, fonts, icons, texts or other files of PTC, no Mathcad branding | The repository can be published |

Not in the first version: units, programs, solve blocks, 3D plots, tables, Excel. What Hypatia does not know in a file survives saving untouched.

## Architecture
Everything except `app` is free of GUI code, so it is tested without a window.

| Crate | Job |
|---|---|
| `model` | Expression tree, regions, worksheet |
| `keymap` | Physical key + modifiers → text or command (xkbcommon, layout `at`), dead keys |
| `edit` | Cursor, placeholders, selection, undo: (tree, command) → tree |
| `layout` | Tree → positioned boxes, using the font's MATH table |
| `render` | Boxes → pixels (tiny-skia), pictures |
| `eval` | Numeric evaluation, top to bottom, then left to right; function library |
| `stats` | Distributions and statistics |
| `cas` | Symbolic trait, FriCAS backend with timeout and restart |
| `mcdx` | Read/write, lossless for what we do not understand |
| `clipboard` | The system's clipboard, one file for each system; dropped files under Wayland and X11 |
| `app` | iced window, ribbon, printing |

`vendor/smithay-clipboard` is the published 0.7.3 (MIT) with our changes (marked "Hypatia"): iced's own clipboard knows only text, and winit gets no dropped files under Wayland.

No key waits for a calculation. Every result is kept under a checksum of its formula and the values in it (`eval/src/kept.rs`), so a key works out only what changed.
What takes longer than a few milliseconds goes on in up to four threads and is grey until it is there; what nobody needs any more is given up. `→` has a thread of its own (`cas/src/background.rs`), FriCAS its own
process, which is started again after a hang or a crash. Drawing: paper and scroll bars are kept, the rest marks its room (`window/pen.rs`), so without a graphics card only what changed is painted. Autosave
goes to a recovery file every two seconds, written by a thread. A crash anywhere must not cost work.

## Where tests, worksheets and pictures come from
Nothing in the repository is taken from a book, from somebody else's worksheets or from PTC's files.
- `examples/`: tasks with our own wording and numbers, typed into Mathcad in the lab and saved by it; see [examples/README.md](../examples/README.md).
- Tests in the code that say "recorded": formulas made up for a question, with what Mathcad showed for them.
- `crates/stats/tests/reference`: calculated with mpmath by `gen_reference.py`.
- `crates/app/tests/pictures`: colour gradients and a chessboard, drawn by a program. The icons are our own drawings (`render/src/icon.rs`).
- Libraries, fonts and everything else of others in the program: [LICENCES.md](LICENCES.md). After every change of `Cargo.lock`: `tools/licences/collect`.
- `layout/src/tahoma.rs`: the letter widths of the free Tahoma that Wine brings (LGPL), not the font.
- [KEYMAP.md](KEYMAP.md): which key does what, read from Mathcad's published list of shortcuts and tried out; the table and its words are ours.

Worksheets of others stay out; `corpus/` is ignored by git for having them beside the code.

## Done
Reading and writing `.mcdx`; the formula editor; pages, texts with formulas and lists, pictures, headers and footers; numbers, complex numbers, vectors and matrices, ranges, statistics;
derivatives, integrals, sums, products, limits; `→` with 18 keywords; x-y plots; ribbon, find and replace, result formats; clipboard, PDF and printing.
Then a battle test against Mathcad: whole tasks, every control, window and display, speed, damaged files, no lost work.

## Open
### 12. Public beta
Parts marked (maintainer) are done by the maintainer only. Nobody else creates, renames or pushes a repository.
- [x] (a) (2026-12-26) Files: nothing in the tree that is personal or taken from other people's worksheets, a book or PTC; this plan as a short public roadmap. Check where every test task, picture and recorded text
      comes from. Tests that needed other people's worksheets get sheets of our own.
- [x] (b) (2026-12-26) Licences of all dependencies, fonts and icons, and FriCAS as a separate program: list them, check that they fit GPL-3.0 and MIT, add the notices they ask for. Also the letter widths in `layout/src/tahoma.rs` (see above).
- [x] (c) (2026-12-26) Setup: README (what it is, state, known differences, pictures of Hypatia only, not affiliated with PTC, Mathcad is their trademark), install and build steps with FriCAS,
      tried in a clean container of Arch and Ubuntu; a clear message when FriCAS is missing; package and CI build from a fresh clone.
- [x] (d) (2026-12-26) Contributors: CONTRIBUTING with the clean-room rule, how to test without Mathcad, templates for issues and pull requests, SECURITY, a changelog and a version number.
- [x] (e) (2026-12-27) Licence: GPL-3.0. Published are the program, its tests, the examples and these documents; the maintainer's recordings of Mathcad and the scripts that make them stay private (folder `lab/`, ignored by git).
- [x] (f) (2026-12-27) Publish: scan the tree for secrets; a new repository from a clean tree with **one commit**; first private, look through it as a stranger would, then public.
      In its settings switch on "Private vulnerability reporting" (Security), as SECURITY.md tells people to use it, and look whether both forms for issues show.
- [ ] 13. Windows and Mac, for classmates: ready to download from the releases, with FriCAS in them, nothing else to install.
  - [x] (a) (2026-12-28) Windows: `.zip` and an installer. Tests, the unpacked program in a folder with an umlaut, and installing, opening a worksheet and uninstalling run on GitHub's machines.
  - [x] (b) (2026-12-28) Mac: a `.dmg` for each kind of processor.
  - [ ] (c) (somebody with such a computer) Try by hand what no test does: the warning at the first start, the keys of a real keyboard, copy and paste with other programs, dropping files, the installer.
  - Open: a double click on an `.mcdx` on a Mac (the window library does not tell which file); Cmd+Q ends the program there without asking (the backup is there at the next start); a signature, which costs money.

**Gate:** someone who knows nothing of the project can install it from the README and solve a first task.

## Open questions
- For the maintainer to decide whether it matters: the forms and the order of solutions in DIFFERENCES.md under "Where the form is another one"; the values are right, and no rule was found for Mathcad's choice.
  Two wrong signs of Mathcad (`t·e^(−|t|)`, `t·e^(−t²) → fourier`) are copied, so that both programs agree. Proposal: leave all of these.
- To be tried once by a person, as the lab cannot: `a<b`, `a>b`, `|x|` with AltGr on a real German (ISO) keyboard; on a real Wayland desktop a formula copied into an editor and text back, a screenshot pasted,
  a picture and an `.mcdx` dropped on the window; a page from a real printer.
- `^` then `2` takes one press on Windows (not recorded): Hypatia does the same. In the lab, under Wine, `2^3` without a space is `2 ³`: the one known difference of every full run (`dead-keys`, `operators`).

## Log
- 2026-11-25: started. 2026-12-25: everything planned for the first version is there. 2026-12-26: battle test done.
- 2026-12-26: step 12 (a). This plan is a short roadmap now. Eight worksheets of our own in `examples/`, with Mathcad's results, take the place of sheets that could not be published; the tests on them run in every `cargo test`
  (before, they were switched off without the files): reading, saving, typing, 66 results of `=`, 45 of `→`, the line breaks of all texts. Opened again, Mathcad and Hypatia show them the same but for the last digits of what is solved with `qnorm`.
  Where everything else comes from was gone through, see above. The first experiments (`spikes/`) are gone. The program itself is unchanged.
  Full run (567 files): only the known `2^3` twice. Tests (545) and clippy clean. Next open: (b).
- 2026-12-26: step 12 (b). Everything of others in the program fits GPL-3.0 and MIT: [LICENCES.md](LICENCES.md). `tools/licences/collect` writes the notices (`THIRD-PARTY-LICENSES.txt`, installed by the package) and stops at
  a licence, font or LGPL protocol it does not know; CI checks that the file is up to date. Found and put right: Noto Sans had the wrong licence beside it (Apache; it is the OFL); two fonts inside libraries (Cantarell, Iced-Icons)
  had no notice; KDE's Wayland protocols are under the LGPL, although their crates say MIT. Two functions in `stats` that read too much like published C code are written anew, with the same results to the last bit.
  Full run (567 files): only the known `2^3` twice. Tests (545) and clippy clean. Next open: (c).
- 2026-12-26: step 12 (c). `README.md` with a first task and two pictures, `packaging/install` (for every distribution; the package uses it, too) and `packaging/try`. The commands of the README were run
  word for word in empty containers of Arch, Ubuntu 24.04 and 26.04, and the first task typed in the window there, by the places of the keys on a US keyboard. CI does the installing the same way (checked with actionlint; not run yet, nothing was pushed).
  Found that way and put right: buttons and bars used the system's font and were cut off with another one, now Noto Sans; the package did not name `libxkbcommon` and the libraries for X11 and Wayland; FriCAS 1.3.10 (Ubuntu 24.04)
  has no zeta function and another order of partial fractions. Without FriCAS the status bar and the formula say how to install it on this distribution, and F5 then works everything out (before, only a new start did).
  In Docker FriCAS 1.3.10 needs `--security-opt seccomp=unconfined`. A wrong line in DIFFERENCES.md (Tab in a plot) is gone.
  Full run (567 files): only the known `2^3` twice. Tests (546) and clippy clean. Next open: (d).
- 2026-12-26: step 12 (d). `CONTRIBUTING.md` (clean-room rule, testing without Mathcad, a new version), `SECURITY.md`, `CHANGELOG.md`, two forms for issues in German and English, a template for pull requests.
  Version 0.1.0: `hypatia --version` names it with FriCAS and the system, the window when the mouse rests on the message at the bottom; a test holds `Cargo.toml`, PKGBUILD and changelog together. An unknown option shows the
  usage (before, it was taken for a file). SECURITY.md says that nothing from a file reaches FriCAS as it is: looked through, and a test keeps it so.
  All commands of CONTRIBUTING.md were run in empty containers of Arch, Ubuntu 24.04 and 26.04, without Mathcad: tests, clippy, format and licences clean. Found that way and put right: clippy of Rust 1.101 complained about one line;
  the README promised Rust 1.89, but it takes 1.95 (`rust-version`; CI has a job for it, not run yet, as nothing was pushed). The forms fit GitHub's schema; how they look there is seen only after publishing, see (f).
  Full run (567 files): only the known `2^3` twice. Tests (548) and clippy clean. Next open: (e) and (f), both for the maintainer.
- 2026-12-27: after the maintainer's first try. Keys follow the desktop's layout instead of their place on an Austrian keyboard: the keymap comes from Wayland (`vendor/smithay-clipboard`) or the names from X11, looked at
  before each key ([KEYMAP.md](KEYMAP.md) has the rule). On an Austrian keyboard every key does the same as before (a test goes through all). The number pad's digits typed nothing with Num Lock on: put right.
  `Strg+P` asks where the PDF goes. Without `lp` and `lpr` the message says that there is no printer. Licence: GPL-3.0-only.
- 2026-12-27: step 12 (e). Everything that stays private is in one folder, `lab/`: the scripts, the notes and the recorded answers. Without it their tests are skipped and all others run. Next open: (f).
- 2026-12-27: everything users read is in German now, like the program: README, DIFFERENCES, KEYMAP, changelog, SECURITY, examples, the forms for issues, the words of `hypatia --help` and `packaging/install`.
- 2026-12-28: step 12 (f) done, the repository is public. Step 13: what depended on Linux has a counterpart now. Without the desktop's keymap a key means what the window says it types (`Keyboard::typed`); the
  Austrian table is in the code, checked against xkbcommon. FriCAS 1.4.0 is taken as its makers built it, with checksums; two things had to be changed in the copy: its manifest says UTF-8 under Windows (else it does not
  start in a folder with an umlaut, `packaging/windows/utf8`), and on a Mac it finds GMP beside it instead of in Homebrew.
- 2026-12-28: the first person with a Mac (macOS 27, Apple's chip) found two things no machine of GitHub's had shown. `^` did nothing: the window library calls the key left of 1 `Backquote` on every Mac keyboard, and we had
  exchanged it with another; now the accent is what the window says is on the key. And FriCAS did not start: SBCL before 2.6.6 wants memory at an address that macOS 27 uses itself. We build it with 2.6.11 now
  (`packaging/macos/fricas`), and the package is tried on macOS 15, 26 and 27. When FriCAS crashes, the message says its last words.
  `x^2` typed with the German and the Austrian layout into the package on macOS 15 and 27 is right. 0.1.0 was never published; the first release is 0.1.1.

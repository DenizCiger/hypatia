# Licences of what others made

Hypatia itself is under the [GNU GPL, version 3](../LICENSE) (chosen on 2026-12-27). This is what it uses of others, checked on 2026-12-26 for GPL-3.0 and MIT:
**everything fits both.** It was read by people who write programs, not by a lawyer.

The notices that have to go with the program are in [THIRD-PARTY-LICENSES.txt](../THIRD-PARTY-LICENSES.txt), with the list of all libraries. Whoever gives
the program to others gives that file with it; the package installs it to `/usr/share/licenses/hypatia/`.

## In the program
| What | Licence | What it asks for |
|---|---|---|
| 295 libraries (Rust crates) | A free choice for most, then Apache-2.0 is taken; else MIT, BSD, Zlib, ISC, CC0, Unicode | Their notices |
| `vendor/smithay-clipboard`, changed | MIT | Its notice, `LICENSE` beside it |
| Rust's standard library | Apache-2.0 or MIT | The licence |
| DejaVu Math TeX Gyre: formulas | Bitstream Vera's, Arev's, AMS's; the rest is public domain | The notices; not sold alone; a changed font needs another name |
| Noto Sans: texts, buttons and bars | SIL Open Font License 1.1 | The notice; not sold alone; the font itself stays under this licence |
| Cantarell, inside `sctk-adwaita`: title of the window where the desktop draws none | SIL Open Font License 1.1 | The same |
| Iced-Icons, inside `iced_graphics`: a tick and arrows | Font Awesome's, SIL Open Font License 1.1; the logo is iced's | The same. The file itself says only "original authors @ fontello.com"; the signs were recognised by their codes and shapes |
| Descriptions of Wayland protocols, inside `wayland-*` | MIT and the like; those of KDE **LGPL-2.1-or-later**, although the crates say MIT | See below |
| Letter widths in `layout/src/tahoma.rs` | Read from Wine's Tahoma, **LGPL-2.1-or-later** | See below |

Only used for building: 45 more crates, all under the same licences. Only in tests: `wayland-server` (MIT) and what mpmath (BSD) calculated.

The icon of the program, the pictures on the buttons, `crates/app/tests/pictures` and all worksheets are our own.

### The two with the LGPL
- **KDE's protocols** (blur, window decoration and others): `winit` and `smithay-client-toolkit` contain code made from them. With GPL-3.0 there is nothing to do.
  With MIT the program may contain them as long as everybody can change that part and build the program again. All sources are open, so everybody can. Whoever
  makes a *closed* program of Hypatia has to look after this alone.
- **The letter widths**: about 300 numbers that say how wide a letter is. No outline, no hinting and no line of the font's program is here, and Microsoft's font has
  the same numbers, which is what Wine's was made for. We take them for facts, not for a part of the font. Should somebody see that differently, the
  LGPL is kept all the same: the origin is named, the licence is there, and the file can be changed. Without the file only the lines of texts would break elsewhere.

## Beside the program
Not in it, not delivered with it; installed by the user or the package.

| What | Licence | How it is used |
|---|---|---|
| FriCAS | BSD-3-Clause | A program of its own, started by Hypatia. Both only send each other lines of text; nothing of it is linked or copied, not even its libraries. So its licence says nothing about Hypatia's, and it would fit anyway |
| libxkbcommon and xkeyboard-config | MIT and the like | Linked when the program starts; the layouts are read from the system |
| glibc, libgcc | LGPL-2.1-or-later; GPL-3.0 with the exception for programs built with it | Linked when the program starts |
| Libraries of Wayland, X11, EGL, Vulkan and D-Bus | MIT, Apache-2.0; D-Bus AFL-2.1 or GPL-2.0-or-later | Loaded if they are there |
| `zenity`, the desktop's portal, `lp` or `lpr`, `setpriv` | LGPL, Apache-2.0, GPL | Programs of their own |

## The mathematics
`crates/stats` and `crates/eval` are our own code for methods from the literature, named where they are used: Loader's way to binomial and Poisson
probabilities, Lentz's continued fractions, Neumaier's sums, the rule of Gauss and Kronrod, a first guess from Abramowitz and Stegun (26.2.23). R has some of
them, too; its GPL would not fit MIT, so nothing may be copied from it, nor from a book. The tables of numbers are values anybody can calculate.

## When a library is added or updated
Run `tools/licences/collect`. It reads `Cargo.lock` and the crates, writes the notices again, and stops when a licence is new, a text is missing, or a crate
brings a font or a protocol under the LGPL that is not known yet. `--check` only tells whether the file is up to date; CI runs it.
A font in `assets/fonts` is replaced together with its `LICENSE-…`.

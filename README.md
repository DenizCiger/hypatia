# Hypatia

A math worksheet for Linux that handles like Mathcad Prime 11 (German): you type formulas where you want them on the paper, `=` calculates,
`→` works with letters. It reads and writes Mathcad's `.mcdx` files.

It was made for practising at home on Linux for exams that are written in Mathcad: the same keys, the same places for the cursor, the same results.
The program speaks German.

![A function, its zeros, its lowest point, an area and a plot in Hypatia](docs/pictures/first-task.png)

*Kurz auf Deutsch: Hypatia ist ein Rechenblatt für Linux, das sich wie Mathcad Prime 11 bedienen lässt und dessen Dateien liest und schreibt.
[Installieren](#install), dann die [erste Aufgabe](#a-first-task).*

> Hypatia is a free project of its own. It is not made, supported or checked by PTC and has nothing to do with the company. Mathcad and Mathcad Prime are trademarks of PTC Inc.
> or its subsidiaries; they are named here only to say what Hypatia works like and which files it reads.

## State
**Beta.** What school work needs is there and was compared with Mathcad in several thousand formulas:

- the formula editor with Mathcad's keys and menus, texts with formulas and lists, pictures, headers and footers, PDF and printing
- numbers, complex numbers, vectors and matrices, ranges, derivatives, integrals, sums, products, limits, statistics and distributions
- `→` with `solve`, `simplify`, `expand`, `factor`, `float`, `substitute`, `assume`, `laplace`, `fourier` and others
- x-y plots

Missing are, among others, **units, programs and solve blocks**. A file that has them can be opened and saved without losing them.
[DIFFERENCES.md](docs/DIFFERENCES.md) is the whole list of what is different from Mathcad. Read its first lines before an exam.

Your work is kept every two seconds and is there again after a crash. Before Hypatia writes over a file for the first time, it keeps the old one as `name.bak`.

![Statistics, a matrix and a system of equations in Hypatia](docs/pictures/second-sheet.png)

## Install
There are no finished packages yet: it is built on your computer, which takes about 5 minutes and 3 GB of disk space.
Besides Hypatia you need **FriCAS**, a free program that calculates the results of `→`. The commands below install it, too.

### Arch Linux and relatives
```sh
sudo pacman -S --needed git base-devel
git clone https://github.com/DenizCiger/hypatia.git
cd hypatia/packaging
makepkg -si
```
If `makepkg` asks which package shall provide `cargo`, take `rust`. To remove it: `sudo pacman -R hypatia`.

### Ubuntu 24.04 and 26.04
```sh
sudo apt update
sudo apt install git build-essential pkg-config libxkbcommon-dev libxkbcommon-x11-0 rustup fricas zenity
rustup default stable
git clone https://github.com/DenizCiger/hypatia.git
cd hypatia
cargo build --release --locked -p hypatia
packaging/install
```
This installs for you alone, into `~/.local`; for everybody: `sudo packaging/install /usr/local`. To remove it: `packaging/install -r` (or `sudo packaging/install -r /usr/local`).
Hypatia is in the menu at once; the command `hypatia` in a terminal may need logging out and in again.

### Other distributions
Not tried. You need Rust 1.95 or newer ([rustup.rs](https://rustup.rs)), a C compiler, `pkg-config`, the development files of `libxkbcommon`, FriCAS, and
`zenity` or a desktop portal for the file dialog; then the last four lines from above.

## A first task
*Where is f(x) = x² − 4·x + 3 zero, where is its lowest point, and how large is the area between the curve and the x-axis?*

Start **Hypatia** from the menu, or `hypatia` in a terminal. Click on the grid: a blue cross shows where the next formula goes. Then type. `Strg` is the key Ctrl, `Umschalt` is Shift, → is the arrow key.

| Type | You see |
|---|---|
| `f(x):x^2` → `-4*x+3` Enter | `f(x) := x² − 4·x + 3`. `:` defines; → leaves the exponent |
| `f(5)=` Enter Enter | `f(5) = 8` |
| `f(x)` `Strg+.` `solve,x` Enter Enter | the zeros, 3 and 1 |
| `Strg+Umschalt+D` `x` → → `f(x)` `Strg+.` `solve,x` Enter Enter | where the derivative is zero: 2 |
| `Strg+Umschalt+I` `1` → → `3` → `f(x)` → → `x=` Enter Enter | the integral from 1 to 3: −1.333. So the area is 4/3 |
| `Strg+2` `f(x)` Tab Tab `x` Enter | the plot |

After a tall formula press Enter twice, else the next one touches it. Click into a formula to change it: everything below follows at once.
`Strg+S` saves, `Strg+Z` takes back, `F2` lists all functions, and everything is also in the ribbon at the top.

More sheets to look at are in [examples](examples/README.md), all keys in [KEYMAP.md](docs/KEYMAP.md).

**The keys are those your keyboard has**: a sign is typed as everywhere else, and a shortcut is `Strg` with the key that types its sign. So `Strg+#` is
Ctrl+Shift+3 on a US keyboard, and `Strg+Umschalt+D` is Ctrl+Shift+D everywhere. The shortcuts themselves are those of the German Mathcad. On a US keyboard four of them have no
key: `≡`, the prime, the product and the norm. Take the ribbon for these.

## If something does not work
- **"FriCAS fehlt" and `?` behind `→`**: install the package `fricas` as the message says, then press `F5`. Everything else works without it.
- **`cargo` says that a newer Rust is needed**: `rustup update stable`.
- **The window stays black or does not open**: start it once with `ICED_BACKEND=tiny-skia hypatia`, which does without the graphics card. If that helps, please report it with the name of the card.
- **No file dialog**: install `zenity`.

Found something else? If it is not in [DIFFERENCES.md](docs/DIFFERENCES.md), it is a fault, and a [report](https://github.com/DenizCiger/hypatia/issues/new/choose) is welcome, in German too:
what you typed, what you saw, what Mathcad shows, and what `hypatia --version` says (the window shows the version when the mouse rests on the message at the bottom).
A hole in security is reported [in private](SECURITY.md).

## For those who want to work on it
[CONTRIBUTING.md](CONTRIBUTING.md) says how to start and how to test; Mathcad is not needed for it. Nothing in here is taken from Mathcad: no code, fonts, icons or texts, and it has to stay so.
[PLAN.md](docs/PLAN.md) has the architecture, the decisions and what is open.
What is new in which version: [CHANGELOG.md](CHANGELOG.md).

## Licence
Hypatia is free software under the [GNU General Public License, version 3](LICENSE). You may use it, change it and pass it on; whoever passes on a changed version gives its source, too, under
the same licence. There is no warranty.

Libraries and fonts of others, and their licences: [LICENCES.md](docs/LICENCES.md) and [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).

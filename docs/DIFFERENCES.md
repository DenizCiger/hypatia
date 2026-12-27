# What is different from Mathcad

For everybody who works in Hypatia and also in Mathcad Prime 11, or gives worksheets to somebody who does. Names of buttons and
keys are the German ones. Compared with Mathcad Prime 11.0 (German, run under Wine); last gone through on 2026-12-26.

What is not listed here is meant to be the same: the keys, where the cursor goes, the results, their form, and the file. If
you find something else, it is a fault: please report it.

**The most important things**
- Units, programs, solve blocks and tables do not exist in Hypatia. A file that has them can be opened and saved without losing them.
- The value of a result is the same, except where Mathcad is wrong ([list](#where-mathcad-is-wrong)). The *form* of a long result of `→` can differ.
- A few habits do not work in Mathcad: `x²` with AltGr+2, `@` for a plot, `|x|+2` typed as it is read ([list](#typing)). Before an exam
  in Mathcad, practise these there.

## What Hypatia does not have
- **Units**: `5 m` is 5 times a name `m`, which is not defined. So are the constants of physics: `c` and `g` have no value until you define them (in Mathcad they are the speed of
  light and gravity), and `°` is no angle: write `30·π/180`.
- **Programs** (`if`, `for`, `while`, `try` …), also as an answer: where Mathcad's `→` answers with cases, Hypatia says which condition is missing.
- **Solve blocks**, own operators, labels set by hand, line breaks inside a formula, the cross product, `∇`, `∈`, `⊛`.
- **Plots** other than x-y plots (polar, contour, 3D, the chart component), tables, Excel.
- **Functions**: there are the ones in the menu "Alle Funktionen", 116 of them. Missing are, among others, `if`, `root`, `interp`, `linterp`, `regress`, `genfit`, `rnd`, and everything that
  reads or writes files.
- **Keywords**: there are `assume coeffs collect expand explicit factor float fourier invfourier invlaplace invztrans laplace parfrac series simplify solve substitute ztrans`. Missing are `cauchy combine
  confrac decomp fully rectangular rewrite standard using`.
- **Matrices with complex numbers** in calculations (`A + 1i`), eigenvectors that are complex or belong to a double eigenvalue, and `eigenvecs`, `norm2` or `sin` of a whole matrix before `→`.
- **Looks**: bold, italic, sizes and colours cannot be chosen, neither in texts nor in formulas. New worksheets are A4 and upright; paper, margins and grid cannot be changed.
- The draft view, page breaks set by hand (`Strg+Eingabe` on paper), separating regions, switching regions off, switching off the automatic calculation. The tabs Eingabe/Ausgabe, Textformatierung, Berechnung and Ressourcen.

What Hypatia does not have is missing in its menus, not grey. The keys for it say so in the status bar.

## Files
- What Hypatia does not know is a grey box at its place. It can be moved and deleted, and is saved as it was. What was calculated there is not known to Hypatia: formulas that need it show an error.
- Kept in the file but not shown: bold and colours in texts, the colour behind formulas and plots. A region switched off in Mathcad is grey and not calculated, as there; a plot switched off is a grey block.
- A text with a table, a link or something else unknown in it can be read, but not changed.
- Damaged regions have a red frame, and the rest of the file can be used. Mathcad refuses such a file until the damaged region is deleted.
- Before Hypatia writes over a file for the first time, it keeps the original as `name.bak`. If the file was changed by another program meanwhile, it asks.
- After a crash the changes are there again, up to the last two seconds.

## Results of `=`
The same to at least 10 digits wherever both were compared.
- `∫` over a pole is an error. Integrals and derivatives come closer to the exact value: 0 where Mathcad shows something like `−1.352·10⁻¹⁵`.
- A slow formula holds up only what needs it; in Mathcad everything below waits.
- Names that are not defined have a red frame here also if they are units or constants of physics in Mathcad.

## Results of `→`
### Where Mathcad is wrong
| Formula | Mathcad | Hypatia |
|---|---|---|
| `∫ 1/x dx` from −1 to 1, with `=` | 0 | an error: there is a pole |
| `∫ 1/cos(x)² dx` from 0 to `π/2` | 0 | `∞` |
| `lim n→∞ (1 − 1/2ⁿ)` | `undefined` | 1 |
| `eˣ = 2^(x+1)`, `solve, x` | `−∞` | the solution |
| `q(x, m) := d/dx m·x²`, then `q(2, x)` | 12 | `4·x` |
| `e^(−\|t\|)·cos(t)`, `fourier` | has a `t` left in it | `(2·ω² + 4)/(ω⁴ + 4)` |
| `t·e^(−\|t\|)` and `t·e^(−t²)`, `fourier` | the wrong sign | **the same wrong sign**, so that both programs agree |
| solutions with `tan(w)` where `w := 0.7` | 21 or 22 digits, the last ones wrong | 20 right digits |

### Where only one of them has a result
Only Hypatia:
- `1 − 0.9ⁿ ≥ 0.95` and `200·e^(−0.3·t) = 50` with `solve`; `x³ + a·x² + b·x + c = 0`; systems such as `c·a = 3`, `c·a⁶ = 5`.
- `∫ tan(x) dx = 1` solved for its limit; `1/(s⁵ + s + 1)` with `invlaplace`; the inverse of `[α β; γ δ]`. Of `x·y = 2`, `x⁴ = y` all five solutions; Mathcad shows three.

Only Mathcad:
- Answers with cases: `e^(−a·t)·Φ(t)` with `fourier`, `Φ(t − a)` with `laplace`, `∫` up to a name with a pole on the way, `x² + y > 0` solved for `x`. For an integral or a sum Hypatia proposes a
  condition that helps, for example `assume, a < π/2`; for transforms and inequalities it cannot.
- `F(s)` and `1/sⁿ` with `invlaplace`; `Σ 1/(n² + 1)`, `Σ 1/nˣ` and `Π (1 + 1/n²)` up to `∞`; `Σ` from `−∞`. A `Σ` over more than 1000 numbers.

### Where the form is another one
The value is the same. If a result looks different, put a number in, or subtract one from the other.
- **Hypatia finishes what Mathcad leaves half worked out**: `3/2 + 3·x` for `3·(1/2) + 3·x`, `(x + 2)/3` for `(3·(x/3) + 2)/3`, `3/4` for `(3/2)/2`, `80` for `64 + 16`, `e^(2·x)` for `(eˣ)²`.
- **No `i` where the value is real**: `eˣ·(2·sin(x) + 3·cos(x))` stays like that with `simplify`, Mathcad writes powers of `e` with `i`. `ln(2 − cos(a))` for `ln(cos(a) − 2) − π·1i`.
- **Numbers instead of long roots**: solutions that need roots over several lines (from a cubic equation, in transforms) are numbers with 20 digits.
- **Order and brackets** in longer sums, polynomials integrated with a name as the limit (`a³/6 + 2·a − 3·a²/2` for `a²·(a − 9)/6 + 2·a`), integrals of cubes of `sin` and `cos`, sums with `combin`.
- **Which solution**: from degree 5 on the order of a pair of complex solutions; which one is shown where there are infinitely many (`x·sin(x) = 1`, `cos(x) = x/5`).
- With `float`, a factor `1.0` is left out in some places, and a whole number stays without `.0` if only a limit had a decimal.

## Typing
Does not work, or not in this way, in Mathcad:
- **`²` and `³`** (AltGr+2, AltGr+3) are powers. In Mathcad they are letters: `x²` is a name there. There, use `^`.
- **`@`** or `Strg+2` inserts a plot; in Mathcad only `Strg+2` or the button does.
- **`|x|+2`** can be typed as it is read. In Mathcad the second `|` opens another pair (`|x·|2+▯||`): leave the first with → instead.
- `.5..2` is a range; in Mathcad it becomes a name, so type `0.5..2`.
- `Strg+Umschalt+B` inserts a picture. `Esc` leaves a formula, a header or footer. `F5` calculates the sheet (in Mathcad `Strg+F5`).

Works in Mathcad, not here:
- What is typed right after `=` is a unit there. Here nothing happens.
- `Strg+P` prints there. Here it asks where to write a PDF, and `Strg+Umschalt+P` prints.

Small differences:
- After a formula was left, undo takes it back as a whole; in Mathcad key by key.
- `Strg+Umschalt+←` and `→` select parts of a formula; in Mathcad the cursor leaves the formula. In a text, Umschalt with an arrow selects a formula like a letter; in Mathcad it goes into it.
- In the search, Tab goes to the field for the replacement; in Mathcad it leaves the field.

## Texts, pictures, headers and footers
- Pasted text comes without its formatting. There are no pictures inside texts.
- Files can be dropped on the window: a picture goes where it is dropped, a worksheet opens in a window of its own. There are no tabs for worksheets.
- A picture that was clicked has a menu with "Löschen".
- Headers and footers: choosing another form of the page number or date replaces the old one; in Mathcad it has to be removed first. A page number can be dragged by any part of it.

## Window and looks
- The look is Hypatia's own. Tabs, groups and their order are Mathcad's, without what Hypatia does not have. In a narrow window ◂ and ▸ or the wheel bring the other groups.
- The wheel with Umschalt moves sideways. Regions beside the paper (from a file) are drawn and can be reached.
- Other fonts: a formula can be a little wider or narrower than in Mathcad. Lines of a text break at the same places.
- A logarithmic axis over very many decades has other numbers beside it (over 13 decades 7 instead of 8).

## Limits
A formula can be 200 parts deep. Results that would make the file too large or too deep are not saved, but worked out again. A picture, or any other part of a file, can have 64 MB, the whole file 512 MB, all pictures together
100 million pixels. A range before `→` can have 10 000 values, a PDF 300 pages.

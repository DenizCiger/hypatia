# German keys, Mathcad Prime 11

v1 keys as listed for "Deutsch" in the shortcut PDF of the local install (checked against the
rendered pages). `Strg` = Ctrl, `Ums` = Shift. `Strg+Ums+8` is Ctrl, Shift and the 8 key.

What counts is the sign a key types in the layout that is switched on, not its place. With Shift, in this order:
1. the sign it types with Shift, if there is a shortcut `Strg+sign`: on a US keyboard Ctrl+Shift+3 types `#` and is `Strg+#`, Ctrl+Shift+= is `Strg++`;
2. else the sign without Shift, as `Strg+Ums+sign`: Ctrl+Shift+4 is `Strg+Ums+4` everywhere;
3. else the sign with Shift, as `Strg+Ums+sign`: for keyboards that type digits with Shift.

On the German and Austrian keyboard the first never happens, so all is as in Mathcad. On a US one `Strg+Ums+Ö`, `Strg+Ä`, `Strg+Ums+3` and
`Strg+Ums+^` have no key; a table of English shortcuts would be one of its own (`crates/keymap/src/shortcuts.rs`).

| Operator | Key | | Operator | Key |
|---|---|---|---|---|
| Definition `:=` | `:` | | Auswertung | `=` |
| Gleich (bold) | `Strg++` | | Globale Definition `≡` | `Strg+Ums+Ö` |
| Symbolisch `→` | `Strg+.` | | New keyword line | `Ums+Eingabe` |
| Ungleich | `<>` | | ≤ / ≥ | `<=` or `Strg+9` / `>=` or `Strg+0` |
| Nicht / Oder | `Strg+Ums+1` / `Strg+Ums+2` | | Und / Xor | `Strg+Ums+7` / `Strg+Ums+5` |
| Division | `/` | | Inline division | `Strg+#` |
| Power | `^` | | Root | `AltGr+ß` gives `\` |
| Absolute, determinant | `AltGr+<` gives `\|` | | Factorial, percent | `!`, `%` |
| Derivative | `Strg+Ums+D` | | Partial derivative | `Strg+D` |
| f′ ("Primzahl" in the PDF) | `Strg+Ä` | | Integral | `Strg+Ums+I` |
| Product / sum | `Strg+Ums+3` / `Strg+Ums+4` | | Limit | `Strg+L` |
| Matrix | `Strg+M` | | Matrix index | `[` |
| Column / row | `Strg+Ums+C` / `Strg+Ums+R` | | Transpose | `Strg+Ums+T` |
| Cross product | `Strg+8` | | Vectorize / norm | `Strg+Ums+6` / `Strg+Ums+^` |
| Range | `..` (step: `,`) | | Matrix column / row insert | `Ums+Leertaste` / `Ums+Eingabe` |
| Multiply without a dot (scale) | `Strg+Ums+U` | | Side of a limit | `+` right, `-` left in the raised place behind the point |
| Subscript | `Strg+-` | | Greek letter | letter, `Strg+G` |
| Label type | `Strg+Q` | | ∞ / π | `Strg+Ums+Z` / `p`, `Strg+G` |
| Text box / block | `Strg+T` / `Strg+Ums+T` | | Math region, in a text a formula | `Strg+Ums+M` |
| List in a text: bullets / numbers | `Strg+Ums+L` / `Strg+Ums+N` | | Item or paragraph in / out | `Tab` / `Ums+Tab` at its start |
| Picture (Hypatia only; a button in Mathcad) | `Strg+Ums+B` | | | |
| Another curve (in a plot's field) | `Ums+Eingabe` | | Next / previous field of a plot | `Tab` / `Ums+Tab` |
| x-y plot | `Strg+2`, Hypatia also `@` | | Table / solve block | `Strg+6` / `Strg+7` |
| Conjugate | `Strg+Ums+9` | | Next / previous region | `Tab` / `Ums+Tab` |
| Bigger selection (an empty place: what it is in) | `Leertaste` | | A word alone becomes a text | `Leertaste` |
| Recalculate sheet | `Strg+F5` | | To visible page | `F5` (Hypatia: the sheet too) |
| Word to operator | `Strg+J` | | All functions | `F2` |
| Find (field in the status bar) | `Strg+F` | | Next hit / leave the field | `Eingabe` / `Esc` |
| Copy / cut, also for other programs | `Strg+C` / `Strg+X` | | Paste, also from other programs | `Strg+V` |
| New / open worksheet, in a window of its own | `Strg+N` / `Strg+O` | | Save / save as / close (asks if there are changes: `S`, `N`, `A` or Esc) | `Strg+S` / `Strg+Ums+S` / `Strg+W` |
| PDF, asks where to | `Strg+P` | | Print | `Strg+Ums+P` |
| Undo / redo | `Strg+Z` / `Strg+Y` | | Select all | `Strg+A` |
| To the start / end of an operand | `Strg+←` / `Strg+→` | | Region as a whole, and back in | `Strg+Eingabe` |
| View and crosshair one page on / back | `Bild ab` / `Bild auf` | | View to the end / start of the sheet | `Strg+Ende` / `Strg+Pos1` |
| Zoom | `Strg`+wheel | | Sideways (Hypatia) | `Umschalt`+wheel |
| Context menu | right button, `Menü`, `Ums+F10` | | Letters over the ribbon | `Alt`, `F10`, or `Alt` with the tab's letter |
| Into a header or footer (also a button) | double click there | | Out of it | double click in the sheet, Hypatia also `Esc` |

Not in Hypatia, the status bar says so: `Strg+8`, `Strg+Q`, `Strg+6`, `Strg+7`, `Strg+J` and the keys of programs below.
In an open menu: arrows, `Eingabe`, underlined letters, `Esc`; `Esc` in a menu opened by its letter goes back to the letters.

Context-dependent: `Strg+Ums+T` (transpose in math, text block elsewhere), `Strg++` (equality in
math, superscript in text). The PDF also lists `Strg+Alt+\` and `Strg+Alt+|`, which are the AltGr
forms above.

Program operators, not v1 but reserved: program `]`, assign `{`, if `}`, else `Strg+Ums+´`,
else if `Strg+Ü`, for `Strg+Ums+Ä`, while `Strg+´`, break `Strg+Ums+ß`, continue `Strg+Ums+Ü`,
try `Strg+ß`; `return` and `alsoif`: type the word, then `Strg+J`.

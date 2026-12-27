# Security

## Reporting a hole
Please **do not write it into a public issue**. On the project's page on GitHub: *Security* → *Report a vulnerability*. Only the maintainer sees that. English or German.

If the button is not there, open an issue that says only that you have found a hole, not what it is, and you will be told where to send it.

Say which version (`hypatia --version`), what happens, and add the file that does it, if there is one. One person does this in their free time: an answer can take a few days.
Please wait with publishing until there is a version without the hole. If you like, the changelog names you.

Only the newest version is looked after.

## What counts
Worksheets come from other people: by mail, from a school's server. **Opening one must never do more than show it.** So a hole is, for example:

- a file (`.mcdx`, a picture in it) that runs a program, or reads or writes files outside of what you save yourself
- a formula or name in a file that gets a command of its own through to FriCAS. FriCAS can start programs, so it only ever gets numbers that were checked,
  the operators and functions we know, and `v1`, `v2`, … in place of the names
- something on the clipboard or dropped on the window that does one of these things

A file that makes Hypatia crash, hang or fill the memory is a fault and not a hole: a normal issue is fine. There are limits against it (see the end of [DIFFERENCES.md](docs/DIFFERENCES.md)).

## Good to know
- Hypatia does not use the Internet: it looks for no updates and sends nothing to anybody, not even after a crash.
- Unsaved work is kept in `~/.local/state/hypatia/recovery`, and the old version of a file beside it as `name.bak`. Both are as readable as your other files.
- Files saved by Mathcad say in them who made them, and Hypatia keeps that. Think of it before you give one away or attach it to an issue.

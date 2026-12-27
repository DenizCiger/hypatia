<!-- English or German. CONTRIBUTING.md has the details; delete what does not apply. -->

**What changes for somebody who uses Hypatia, and why?**


**How do you know that Mathcad does the same?** <!-- a test in the code, tried in Mathcad (which version), its public documentation, or: not known -->


- [ ] Nothing in here comes from Mathcad's files, from decompiling, from a book or from other people's worksheets (clean-room rule)
- [ ] There is a test that fails without the change
- [ ] `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` are clean
- [ ] No recorded answer of Mathcad was changed to fit the program
- [ ] `docs/DIFFERENCES.md` and `CHANGELOG.md` say it, if users notice it
- [ ] `tools/licences/collect` was run, if `Cargo.lock` changed

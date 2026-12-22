# 1. Build for Windows 7 with the tier 3 win7 targets

Rust 1.78 raised the minimum of the regular Windows targets to Windows 10.
Staying on Rust 1.77 would have frozen every dependency at early 2024 versions,
without security fixes.

We use a current stable compiler with the `*-win7-windows-gnu` targets. They are
tier 3, so the standard library is compiled from source with `-Zbuild-std`,
which stable accepts with `RUSTC_BOOTSTRAP=1`. The mingw-w64 variant links
against `msvcrt.dll`, part of Windows 7, where the UCRT is an optional update.

## Consequences

- The compiler version is pinned in `tools/docker/`; upgrades need a full test.
- Libraries may still call newer functions, and one missing import keeps the
  program from starting. `tools/check_win7_imports.py` compares every import
  with Microsoft's metadata, and packaging fails if it finds a problem. It
  already caught `combase.dll` and `ProcessPrng`.
- Dependencies pinned for this reason carry a comment in `Cargo.toml`.
- Wine, used for tests, has functions that Windows 7 lacks. It cannot replace a
  test on a real Windows 7 machine before a release.

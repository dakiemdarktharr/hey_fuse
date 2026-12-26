# Porting Fuse to Rust

Each crate here is the C# project of the same name under `../src`. The C# code is the specification; read it whole before writing, with its tests.

## What a port must be
- **The same behaviour**, down to the user's words, file formats, limits and timings. A bug found in the C# is reported, not silently changed.
- **The contracts of `contracts/`**, which differ from C#: no async (work runs on the caller's thread and takes a `Cancel`), one `Fail` type, one `Sink` of events per module. Do not edit that crate; ask the coordinator.
- **Idiomatic Rust**, not C# spelled in Rust: ownership instead of locks where possible, `Drop` for every hook, handle and COM object, enums instead of nullable pairs. Small functions, no clever macros.
- **Light.** No async runtime. A new dependency needs a reason; shared ones come from `[workspace.dependencies]`. No thread may poll while Fuse is idle.
- **Safe.** `unsafe` only around Windows calls, in one module per crate where that is practical, each block with a `SAFETY:` line when it is not obvious. No `unwrap` on anything the user, Windows, a file or a model decides.
- **Commented like the C#**: why, not what, in plain English; keep the reasons the C# comments give.

## Tests
Port every C# test by its behaviour, in the crate's `src` beside the code or in `tests/`, named as a sentence. If one cannot apply, list it with the reason. Tests never call a paid API, open the user's apps, move the mouse, or leave files behind.

## Commands (Git Bash)
```sh
. /d/heyfuse/.tools/rust/env.sh   # toolchain, one shared target folder, at most 6 jobs
cd /d/heyfuse/rust
cargo fmt -p fuse-core && cargo clippy -q -p fuse-core --all-targets && cargo test -q -p fuse-core
```
Only build your own crate (`-p`). `.env.local` holds a secret: never open it. Nobody but the coordinator uses git.

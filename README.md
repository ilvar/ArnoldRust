# ArnoldRust

A standalone interpreter for [ArnoldC](https://github.com/lhartikk/ArnoldC), written in Rust.

## Quick start

Build and run the interpreter from source:

```sh
cargo run --locked --release -- examples/Hello.arnoldc
```

GitHub Actions packages a standalone Linux x86-64 interpreter as `arnoldrust-linux-x86_64.tar.gz` and publishes it on version tags. Extract an interpreter archive alongside an ArnoldC source file such as [Hello.arnoldc](examples/Hello.arnoldc), then run:

```sh
./arnoldrust Hello.arnoldc
```

ArnoldRust reads integer input from stdin and prints to stdout. The `--run` and `-run` flags are aliases for the default invocation.

## Language support

ArnoldRust supports integer input, printing, branches, loops, and methods, including forward calls and recursion. Assignment operations run in order, and arithmetic uses signed 32-bit integers with wraparound. Programs need one `IT'S SHOWTIME` block. Errors include the ArnoldC source line.

Run `cargo test --locked` to check the interpreter against examples adapted from the upstream ArnoldC tests. Source and fixtures are distributed under Apache-2.0. See [LICENSE](LICENSE).

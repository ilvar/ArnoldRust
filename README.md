# ArnoldRust

A standalone compiler for [ArnoldC](https://github.com/lhartikk/ArnoldC) on Linux x86-64. It writes ELF executables directly. The prebuilt compiler and the programs it produces need no Rust, C compiler, linker, or language runtime installed.

## Quick start

Download `arnoldrust-linux-x86_64.tar.gz` from [GitHub Releases](https://github.com/ilvar/ArnoldRust/releases/latest), then extract it alongside an ArnoldC source file such as [Hello.arnoldc](examples/Hello.arnoldc):

```sh
tar -xzf arnoldrust-linux-x86_64.tar.gz
./arnoldrust --run Hello.arnoldc
./arnoldrust Hello.arnoldc -o hello
./hello
```

Without `-o`, the executable goes next to the input with its extension removed. `--run` builds and executes that same file. `--emit-c` is the portable alternative when targeting another platform or compiling with a C toolchain:

```sh
./arnoldrust --emit-c Hello.arnoldc -o hello.c
cc -std=c11 hello.c -o hello
```

To build from source instead, run `cargo build --locked --release`. GitHub Actions also builds downloadable Linux binaries on pushes and publishes the archive on version tags.

## Language support

ArnoldRust supports integer input, printing, branches, loops, and methods, including forward calls and recursion. Assignment operations run in order, and arithmetic uses signed 32-bit integers with wraparound. Compilation errors identify the ArnoldC source line. A program needs one `IT'S SHOWTIME` block to produce an executable.

Run `cargo test` to check compiled programs against examples adapted from the upstream ArnoldC tests. Source and fixtures are distributed under Apache-2.0; see [LICENSE](LICENSE).

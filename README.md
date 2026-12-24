# ArnoldRust

A Rust compiler for [ArnoldC](https://github.com/lhartikk/ArnoldC). It lowers ArnoldC to C11 and uses your system C compiler to produce a native executable. The resulting program needs neither ArnoldRust nor a language runtime to start.

## Quick start

Install stable Rust and a C11 compiler available as `cc`. Set `CC` to the compiler executable if it has another name.

```sh
cargo run -- --run examples/Hello.arnoldc
cargo run -- examples/Hello.arnoldc -o hello
./hello
```

Without `-o`, the executable goes next to the input with its `.arnoldc` extension removed (or replaced with `.exe` on Windows). `--run` builds and executes that same artifact. To inspect the generated C or compile it yourself:

```sh
cargo run -- --emit-c examples/Hello.arnoldc -o hello.c
cc -std=c11 hello.c -o hello
```

## Language support

ArnoldRust supports integer input, printing, branches, loops, and methods, including forward calls and recursion. Assignment operations run in order, and arithmetic uses signed 32-bit integers with wraparound. Compilation errors identify the ArnoldC source line. A program needs one `IT'S SHOWTIME` block to produce an executable.

Run `cargo test` to check compiled programs against examples adapted from the upstream ArnoldC tests. Source and fixtures are distributed under Apache-2.0; see [LICENSE](LICENSE).

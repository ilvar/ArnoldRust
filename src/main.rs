use std::{
    env,
    error::Error,
    ffi::{OsStr, OsString},
    fs,
    io::{self, Write},
    path::{self, Path, PathBuf},
    process::{self, Command, ExitStatus, Stdio},
};

const USAGE: &str = "\
Usage: arnoldrust [--emit-c | --run] [-o OUTPUT] INPUT.arnoldc
       arnoldrust --help

By default, build a native executable next to INPUT.
  --emit-c      Write C11 source instead (default output: INPUT with .c extension)
  --run, -run   Build and run the native executable
  -o OUTPUT     Set the output path
  -h, --help    Show this help
  --            End option parsing

Native builds use cc, or the executable specified by CC.";

type Result<T, E = Box<dyn Error>> = std::result::Result<T, E>;

#[derive(Clone, Copy)]
enum Mode {
    Build,
    EmitC,
    Run,
}

enum Action {
    Help,
    Compile {
        mode: Mode,
        input: PathBuf,
        output: Option<PathBuf>,
    },
}

fn looks_like_option(arg: &OsStr) -> bool {
    arg != "-" && arg.as_encoded_bytes().starts_with(b"-")
}

fn parse_args() -> Result<Action> {
    let mut args = env::args_os().skip(1).peekable();
    if args
        .peek()
        .is_some_and(|arg| arg == "--help" || arg == "-h")
    {
        args.next();
        return if args.next().is_none() {
            Ok(Action::Help)
        } else {
            Err("--help cannot be combined with other arguments".into())
        };
    }

    let (mut mode, mut input, mut output) = (None, None, None);
    let mut options = true;
    while let Some(arg) = args.next() {
        if options {
            match arg.to_str() {
                Some("--") => {
                    options = false;
                    continue;
                }
                Some("--emit-c" | "--run" | "-run") => {
                    if mode.is_some() {
                        return Err("specify only one of --emit-c or --run, once".into());
                    }
                    mode = Some(if arg == "--emit-c" {
                        Mode::EmitC
                    } else {
                        Mode::Run
                    });
                    continue;
                }
                Some("-o") => {
                    if output.is_some() {
                        return Err("specify -o only once".into());
                    }
                    let value = args
                        .next()
                        .filter(|value| !looks_like_option(value))
                        .ok_or("-o requires an output path")?;
                    output = Some(PathBuf::from(value));
                    continue;
                }
                Some("--help" | "-h") => {
                    return Err("--help cannot be combined with other arguments".into());
                }
                _ if looks_like_option(&arg) => {
                    return Err(format!("unknown option: {}", arg.to_string_lossy()).into());
                }
                _ => {}
            }
        }
        if input.is_some() {
            return Err("specify exactly one input path".into());
        }
        input = Some(PathBuf::from(arg));
    }

    Ok(Action::Compile {
        mode: mode.unwrap_or(Mode::Build),
        input: input.ok_or("missing input path; see --help")?,
        output,
    })
}

fn check_output(input: &Path, output: &Path) -> Result<()> {
    let reject = || format!("output would overwrite input: {}", output.display());
    if input == output {
        return Err(reject().into());
    }

    let destination = match output.canonicalize() {
        Ok(path) => path,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!("cannot resolve output {}: {error}", output.display()).into());
        }
    };
    let original = input.canonicalize()?;
    if original == destination {
        return Err(reject().into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;

        let original = fs::metadata(original)?;
        let destination = fs::metadata(destination)?;
        if original.dev() == destination.dev() && original.ino() == destination.ino() {
            return Err(reject().into());
        }
    }
    Ok(())
}

// Stage beside the final path so publishing the finished file needs only a rename.
struct StagingDir(PathBuf);

impl StagingDir {
    fn create(output: &Path) -> io::Result<Self> {
        let directory = output
            .parent()
            .filter(|_| output.file_name().is_some())
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "missing output file name")
            })?;
        let builder = fs::DirBuilder::new();
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = builder;
            builder.mode(0o700);
            builder
        };
        let pid = process::id();
        let mut index = 0u64;
        loop {
            let path = directory.join(format!(".arnoldrust-{pid}-{index}"));
            index += 1;
            if path == output {
                continue;
            }
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
    }
}

impl Drop for StagingDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn build_native(source: &str, output: &Path) -> Result<()> {
    let compiler = env::var_os("CC").unwrap_or_else(|| OsString::from("cc"));
    let mut child = Command::new(&compiler)
        .args(["-x", "c", "-std=c11", "-O2", "-o"])
        .arg(output)
        .arg("-")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot start C compiler {compiler:?}: {error}"))?;
    let written = child
        .stdin
        .take()
        .expect("piped compiler stdin")
        .write_all(source.as_bytes());
    let status = child
        .wait()
        .map_err(|error| format!("cannot wait for C compiler: {error}"))?;
    if !status.success() {
        return Err(format!("C compiler exited with {status}").into());
    }
    written.map_err(|error| format!("cannot write C source to compiler: {error}"))?;
    Ok(())
}

fn write_output(source: &str, mode: Mode, output: &Path) -> Result<()> {
    let stage = StagingDir::create(output)
        .map_err(|error| format!("cannot stage output {}: {error}", output.display()))?;
    let staged = stage.0.join("output");
    let staged = match mode {
        Mode::EmitC => {
            let staged = staged.with_extension("c");
            fs::write(&staged, source).map_err(|error| {
                format!("cannot write C source for {}: {error}", output.display())
            })?;
            staged
        }
        Mode::Build | Mode::Run => {
            let staged = staged.with_extension(env::consts::EXE_EXTENSION);
            build_native(source, &staged)?;
            staged
        }
    };
    fs::rename(staged, output)
        .map_err(|error| format!("cannot install output {}: {error}", output.display()))?;
    Ok(())
}

fn exit_status_code(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    1
}

fn run() -> Result<i32> {
    let Action::Compile {
        mode,
        input,
        output,
    } = parse_args()?
    else {
        println!("{USAGE}");
        return Ok(0);
    };

    let input = path::absolute(input)?;
    let output = match output {
        Some(output) => path::absolute(output)?,
        None => input.with_extension(match mode {
            Mode::EmitC => "c",
            Mode::Build | Mode::Run => env::consts::EXE_EXTENSION,
        }),
    };
    check_output(&input, &output)?;
    let source = fs::read_to_string(&input)
        .map_err(|error| format!("cannot read {}: {error}", input.display()))?;
    let c = arnoldrust::compile(&source)?;
    write_output(&c, mode, &output)?;

    if let Mode::Run = mode {
        let status = Command::new(&output)
            .status()
            .map_err(|error| format!("cannot run {}: {error}", output.display()))?;
        return Ok(exit_status_code(status));
    }
    Ok(0)
}

fn main() {
    match run() {
        Ok(0) => {}
        Ok(code) => process::exit(code),
        Err(error) => {
            eprintln!("arnoldrust: {error}");
            process::exit(1);
        }
    }
}

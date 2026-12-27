use std::{env, error::Error, fs, io, path::PathBuf, process};

const USAGE: &str = "\
Usage: arnoldrust [--run] [--] INPUT.arnoldc
       arnoldrust --help

Interpret an ArnoldC source file, reading integers from stdin and printing to stdout.
  --run, -run   Interpret the source file (also the default)
  -h, --help    Show this help
  --            End option parsing";

fn run() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1).peekable();
    if args
        .peek()
        .is_some_and(|arg| arg == "--help" || arg == "-h")
    {
        args.next();
        if args.next().is_some() {
            return Err("--help cannot be combined with other arguments".into());
        }
        println!("{USAGE}");
        return Ok(());
    }

    let mut input = None;
    let mut options = true;
    let mut explicit_run = false;
    for arg in args {
        if options {
            match arg.to_str() {
                Some("--") => {
                    options = false;
                    continue;
                }
                Some("--run" | "-run") => {
                    if explicit_run {
                        return Err("specify --run only once".into());
                    }
                    explicit_run = true;
                    continue;
                }
                _ if arg != "-" && arg.as_encoded_bytes().starts_with(b"-") => {
                    return Err(format!("unknown option: {}", arg.to_string_lossy()).into());
                }
                _ => {}
            }
        }
        if input.replace(PathBuf::from(arg)).is_some() {
            return Err("specify exactly one input path".into());
        }
    }

    let input = input.ok_or("missing input path (see --help)")?;
    let source = fs::read_to_string(&input)
        .map_err(|error| format!("cannot read {}: {error}", input.display()))?;
    arnoldrust::interpret(&source, io::stdin().lock(), io::stdout().lock())?;
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("arnoldrust: {error}");
        process::exit(1);
    }
}

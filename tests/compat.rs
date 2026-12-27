use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        loop {
            let id = ID.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("arnoldrust-test-{}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => panic!("cannot create {}: {err}", path.display()),
            }
        }
    }

    fn write(&self, name: &str, content: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, content).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn interpreter() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_arnoldrust"));
    command.env_clear().env("PATH", "");
    command
}

fn run(mut command: Command, input: &[u8]) -> Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if !input.is_empty() {
        let result = child.stdin.take().unwrap().write_all(input);
        if let Err(err) = result {
            assert_eq!(err.kind(), std::io::ErrorKind::BrokenPipe);
        }
    }
    child.wait_with_output().unwrap()
}

fn stdout(result: Output) -> String {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

#[test]
fn interprets_upstream_examples() {
    let dir = Scratch::new();
    for (i, case) in include_str!("cases.txt")
        .split_terminator("===\n")
        .enumerate()
    {
        let (source, output) = case.split_once("---\n").unwrap();
        let source_path = dir.write(&format!("Example{i}.arnoldc"), source);
        let mut cli = interpreter();
        cli.arg(source_path);
        let input: &[u8] = if source.contains("I WANT TO ASK YOU A BUNCH OF QUESTIONS") {
            b"123\n"
        } else {
            b""
        };
        assert_eq!(stdout(run(cli, input)), output, "case {i}\n{source}");
    }
}

#[test]
fn wide_calls_pass_arguments_by_value_and_keep_caller_locals() {
    let dir = Scratch::new();
    let source = dir.write(
        "calls.arnoldc",
        "IT'S SHOWTIME\n\
        HEY CHRISTMAS TREE result\nYOU SET US UP 0\n\
        HEY CHRISTMAS TREE untouched\nYOU SET US UP 8\n\
        GET YOUR ASS TO MARS result\nDO IT NOW wide 1 2 3 4 5 6 7 untouched\n\
        TALK TO THE HAND result\nTALK TO THE HAND untouched\n\
        GET YOUR ASS TO MARS result\nDO IT NOW wide -2 2 3 4 5 6 -7 untouched\n\
        TALK TO THE HAND result\n\
        GET YOUR ASS TO MARS result\nDO IT NOW implicit\n\
        TALK TO THE HAND result\nYOU HAVE BEEN TERMINATED\n\
        LISTEN TO ME VERY CAREFULLY wide\n\
        I NEED YOUR CLOTHES YOUR BOOTS AND YOUR MOTORCYCLE a\n\
        I NEED YOUR CLOTHES YOUR BOOTS AND YOUR MOTORCYCLE b\n\
        I NEED YOUR CLOTHES YOUR BOOTS AND YOUR MOTORCYCLE c\n\
        I NEED YOUR CLOTHES YOUR BOOTS AND YOUR MOTORCYCLE d\n\
        I NEED YOUR CLOTHES YOUR BOOTS AND YOUR MOTORCYCLE e\n\
        I NEED YOUR CLOTHES YOUR BOOTS AND YOUR MOTORCYCLE f\n\
        I NEED YOUR CLOTHES YOUR BOOTS AND YOUR MOTORCYCLE g\n\
        I NEED YOUR CLOTHES YOUR BOOTS AND YOUR MOTORCYCLE h\n\
        GIVE THESE PEOPLE AIR\n\
        GET TO THE CHOPPER h\nHERE IS MY INVITATION h\nGET UP g\nYOU'RE FIRED a\nENOUGH TALK\n\
        I'LL BE BACK h\nHASTA LA VISTA, BABY\n\
        LISTEN TO ME VERY CAREFULLY implicit\nGIVE THESE PEOPLE AIR\nHASTA LA VISTA, BABY",
    );
    let mut cli = interpreter();
    cli.arg(source);
    assert_eq!(stdout(run(cli, b"")), "15\n8\n-2\n1\n");
}

#[test]
fn signed_arithmetic_and_old_assignment_value() {
    let dir = Scratch::new();
    let source = dir.write("integers.arnoldc", "IT'S SHOWTIME\n\
        HEY CHRISTMAS TREE x\nYOU SET US UP 2147483647\n\
        GET TO THE CHOPPER x\nHERE IS MY INVITATION x\nGET UP 1\nENOUGH TALK\n\
        TALK TO THE HAND x\n\
        GET TO THE CHOPPER x\nHERE IS MY INVITATION x\nHE HAD TO SPLIT -1\nENOUGH TALK\n\
        TALK TO THE HAND x\n\
        GET TO THE CHOPPER x\nHERE IS MY INVITATION x\nI LET HIM GO -1\nENOUGH TALK\n\
        TALK TO THE HAND x\n\
        GET TO THE CHOPPER x\nHERE IS MY INVITATION -7\nI LET HIM GO 3\nENOUGH TALK\n\
        TALK TO THE HAND x\n\
        GET TO THE CHOPPER x\nHERE IS MY INVITATION -2147483648\nGET DOWN 1\nGET UP x\nENOUGH TALK\n\
        TALK TO THE HAND x\n\
        GET TO THE CHOPPER x\nHERE IS MY INVITATION 2147483647\nYOU'RE FIRED 2\nENOUGH TALK\n\
        TALK TO THE HAND x\nYOU HAVE BEEN TERMINATED");
    let mut cli = interpreter();
    cli.arg(source);
    assert_eq!(
        stdout(run(cli, b"")),
        "-2147483648\n-2147483648\n0\n-1\n2147483646\n-2\n"
    );
}

#[test]
fn input_reads_multiple_tokens_and_reports_invalid_numbers() {
    const READ: &str = "DO IT NOW\nI WANT TO ASK YOU A BUNCH OF QUESTIONS AND I WANT TO HAVE THEM ANSWERED IMMEDIATELY\n";
    let dir = Scratch::new();
    let source = dir.write(
        "input.arnoldc",
        &format!(
            "IT'S SHOWTIME\nHEY CHRISTMAS TREE x\nYOU SET US UP 0\n\
        GET YOUR ASS TO MARS x\n{READ}TALK TO THE HAND x\n\
        GET YOUR ASS TO MARS x\n{READ}TALK TO THE HAND x\nYOU HAVE BEEN TERMINATED"
        ),
    );
    let run_source = |input| {
        let mut cli = interpreter();
        cli.arg(&source);
        run(cli, input)
    };
    assert_eq!(
        stdout(run_source(b" +2147483647\t-2147483648")),
        "2147483647\n-2147483648\n"
    );
    let split_token = format!("{}+2147483647\t-2147483648", " ".repeat(4095));
    assert_eq!(
        stdout(run_source(split_token.as_bytes())),
        "2147483647\n-2147483648\n"
    );
    for (input, message) in [
        ("-2147483649", "out of range"),
        ("12x", "expected"),
        ("+", "expected"),
        ("", "expected"),
    ] {
        let result = run_source(input.as_bytes());
        assert!(!result.status.success(), "{input:?}");
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(message),
            "{input:?}"
        );
    }
}

#[test]
fn arithmetic_faults_fail_at_runtime() {
    let dir = Scratch::new();
    for (operator, message) in [
        ("HE HAD TO SPLIT", "division by zero"),
        ("I LET HIM GO", "remainder by zero"),
    ] {
        let source = dir.write("zero.arnoldc", &format!("IT'S SHOWTIME\nHEY CHRISTMAS TREE x\nYOU SET US UP 0\n\
            GET TO THE CHOPPER x\nHERE IS MY INVITATION 1\n{operator} 0\nENOUGH TALK\nYOU HAVE BEEN TERMINATED"));
        let mut cli = interpreter();
        cli.arg(source);
        let result = run(cli, b"");
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains(message));
    }
}

#[test]
fn rejects_malformed_and_ill_typed_programs() {
    for source in [
        "",
        "IT'S SHOWTIME",
        "IT'S SHOWTIME\nCHILL\nYOU HAVE BEEN TERMINATED",
        "IT'S SHOWTIME\nTALK TO THE HAND 1);evil(\nYOU HAVE BEEN TERMINATED",
    ] {
        assert!(arnoldrust::interpret(source, &b""[..], std::io::sink()).is_err());
    }
    for (statement, methods, expected) in [
        (
            "TALK TO THE HAND missing",
            "",
            "variable missing has not been declared",
        ),
        (
            "DO IT NOW missing",
            "",
            "method missing has not been declared",
        ),
        (
            "DO IT NOW named 1",
            "LISTEN TO ME VERY CAREFULLY named\nHASTA LA VISTA, BABY",
            "expects 0 arguments, got 1",
        ),
        ("I'LL BE BACK 1", "", "cannot return a value"),
    ] {
        let source = format!("IT'S SHOWTIME\n{statement}\nYOU HAVE BEEN TERMINATED\n{methods}");
        let error = arnoldrust::interpret(&source, &b""[..], std::io::sink())
            .unwrap_err()
            .to_string();
        assert!(error.starts_with("line 2:"), "{error}");
        assert!(error.contains(expected), "{error}");
    }
    let source = "IT'S SHOWTIME\nBECAUSE I'M GOING TO SAY PLEASE 0\nHEY CHRISTMAS TREE x\n\
        YOU SET US UP 1\nYOU HAVE NO RESPECT FOR LOGIC\nTALK TO THE HAND x\nYOU HAVE BEEN TERMINATED";
    let error = arnoldrust::interpret(source, &b""[..], std::io::sink())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("line 6: variable x may be uninitialized"),
        "{error}"
    );
}

#[test]
fn cli_runs_source_without_writing_files() {
    let dir = Scratch::new();
    let program =
        "IT'S SHOWTIME\r\nTALK TO THE HAND \"café??/\nline\0end\"\r\nYOU HAVE BEEN TERMINATED\r\n";
    let source = dir.write("with spaces.arnoldc", program);
    for flags in [&[][..], &["--run"][..], &["-run"][..], &["--"][..]] {
        let mut cli = interpreter();
        cli.args(flags).arg(&source);
        assert_eq!(stdout(run(cli, b"")), "café??/\nline\0end\n");
    }
    for flag in ["--emit-c", "-o"] {
        let result = interpreter().arg(flag).arg(&source).output().unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("unknown option"));
    }
    assert_eq!(fs::read_to_string(&source).unwrap(), program);
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn returns_through_loops_and_deeply_recursive_calls() {
    let source = "IT'S SHOWTIME\n\
        HEY CHRISTMAS TREE result\nYOU SET US UP 0\n\
        GET YOUR ASS TO MARS result\nDO IT NOW countdown 10000\n\
        TALK TO THE HAND result\nYOU HAVE BEEN TERMINATED\n\
        LISTEN TO ME VERY CAREFULLY countdown\n\
        I NEED YOUR CLOTHES YOUR BOOTS AND YOUR MOTORCYCLE n\nGIVE THESE PEOPLE AIR\n\
        STICK AROUND n\n\
        GET TO THE CHOPPER n\nHERE IS MY INVITATION n\nGET DOWN 1\nENOUGH TALK\n\
        GET YOUR ASS TO MARS n\nDO IT NOW countdown n\n\
        I'LL BE BACK n\nCHILL\nI'LL BE BACK 42\nHASTA LA VISTA, BABY";
    let mut output = Vec::new();
    arnoldrust::interpret(source, &b""[..], &mut output).unwrap();
    assert_eq!(output, b"42\n");
}

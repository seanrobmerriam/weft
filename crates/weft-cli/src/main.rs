//! The `weft` command. Subcommands arrive slice by slice, starting with `weft fmt`.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "weft", version, about = "Tools for the Weft alternate web")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Format `.weft` files in the one canonical style.
    Fmt {
        /// Report files that are not formatted, and fail, instead of rewriting them.
        #[arg(long)]
        check: bool,
        /// Files or directories to format (directories are searched for `.weft` files).
        /// Use `-` to format standard input to standard output. Defaults to `.`.
        paths: Vec<PathBuf>,
    },
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Fmt { check, paths } => fmt(check, paths),
    }
}

fn fmt(check: bool, paths: Vec<PathBuf>) -> ExitCode {
    if paths.len() == 1 && paths[0] == Path::new("-") {
        return fmt_stdin(check);
    }
    let roots = if paths.is_empty() {
        vec![PathBuf::from(".")]
    } else {
        paths
    };
    let mut files = Vec::new();
    for root in &roots {
        if root.is_file() {
            files.push(root.clone());
        } else {
            collect(root, &mut files);
        }
    }
    files.sort();
    let mut failed = false;
    for file in files {
        let src = match std::fs::read_to_string(&file) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("{}: {e}", file.display());
                failed = true;
                continue;
            }
        };
        let formatted = match weft_syntax::format(&src) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("{}:{e}", file.display());
                failed = true;
                continue;
            }
        };
        if formatted == src {
            continue;
        }
        if check {
            println!("{}", file.display());
            failed = true;
        } else if let Err(e) = std::fs::write(&file, formatted) {
            eprintln!("{}: {e}", file.display());
            failed = true;
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn fmt_stdin(check: bool) -> ExitCode {
    let mut src = String::new();
    if let Err(e) = std::io::stdin().read_to_string(&mut src) {
        eprintln!("<stdin>: {e}");
        return ExitCode::FAILURE;
    }
    match weft_syntax::format(&src) {
        Ok(formatted) if check => {
            if formatted == src {
                ExitCode::SUCCESS
            } else {
                println!("<stdin>");
                ExitCode::FAILURE
            }
        }
        Ok(formatted) => {
            let _ = std::io::stdout().write_all(formatted.as_bytes());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("<stdin>:{e}");
            ExitCode::FAILURE
        }
    }
}

fn collect(path: &Path, files: &mut Vec<PathBuf>) {
    if path.is_dir() {
        let Ok(entries) = std::fs::read_dir(path) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let hidden = p
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.') || n == "target");
            if !hidden {
                collect(&p, files);
            }
        }
    } else if path.extension().is_some_and(|e| e == "weft") {
        files.push(path.to_path_buf());
    }
}

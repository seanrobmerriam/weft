//! The `weft` command. Subcommands arrive slice by slice: `fmt`, then `check` and `test`,
//! then `layout`, then `render` and `run`.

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
    /// Type-check `.weft` files.
    Check {
        /// Files or directories to check. Defaults to `.`.
        paths: Vec<PathBuf>,
    },
    /// Run the `tests` blocks in `.weft` files.
    Test {
        /// Files or directories to test. Defaults to `.`.
        paths: Vec<PathBuf>,
    },
    /// Print the layout tree of a module's document, or of a component mounted with its
    /// default props.
    Layout {
        /// The `.weft` file.
        file: PathBuf,
        /// The component to mount. Defaults to the document, or the only component.
        #[arg(long)]
        component: Option<String>,
        /// The inline size to lay out in, in pixels.
        #[arg(long, default_value_t = 800.0)]
        width: f32,
    },
    /// Paint a module's document, or a component mounted with its default props, to a
    /// PNG with the deterministic software rasterizer.
    Render {
        /// The `.weft` file.
        file: PathBuf,
        /// The PNG file to write.
        #[arg(long)]
        out: PathBuf,
        /// The component to mount. Defaults to the document, or the only component.
        #[arg(long)]
        component: Option<String>,
        /// The inline size to lay out in, in pixels.
        #[arg(long, default_value_t = 800.0)]
        width: f32,
    },
    /// Open a module's document, or a component mounted with its default props, in a
    /// window. Clicks run `on:click` handlers and timers fire on the real clock.
    Run {
        /// The `.weft` file.
        file: PathBuf,
        /// The component to mount. Defaults to the document, or the only component.
        #[arg(long)]
        component: Option<String>,
    },
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Fmt { check, paths } => fmt(check, paths),
        Command::Check { paths } => check(paths),
        Command::Test { paths } => test(paths),
        Command::Layout {
            file,
            component,
            width,
        } => layout(&file, component.as_deref(), width),
        Command::Render {
            file,
            out,
            component,
            width,
        } => render(&file, &out, component.as_deref(), width),
        Command::Run { file, component } => run(&file, component.as_deref()),
    }
}

fn files(paths: Vec<PathBuf>) -> Vec<PathBuf> {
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
    files
}

fn read(file: &Path) -> Option<String> {
    match std::fs::read_to_string(file) {
        Ok(s) => Some(s),
        Err(e) => {
            eprintln!("{}: {e}", file.display());
            None
        }
    }
}

fn check(paths: Vec<PathBuf>) -> ExitCode {
    let mut failed = false;
    for file in files(paths) {
        let Some(src) = read(&file) else {
            failed = true;
            continue;
        };
        if let Err(e) = weft_types::check(&src) {
            eprintln!("{}:{e}", file.display());
            failed = true;
        } else if let Err(e) = weft_style::module_styles(&src) {
            eprintln!("{}:{e}", file.display());
            failed = true;
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn layout(file: &Path, component: Option<&str>, width: f32) -> ExitCode {
    let Some(src) = read(file) else {
        return ExitCode::FAILURE;
    };
    match weft_test::layout_module(&src, component, width) {
        Ok(tree) => {
            print!("{tree}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{}:{e}", file.display());
            ExitCode::FAILURE
        }
    }
}

fn render(file: &Path, out: &Path, component: Option<&str>, width: f32) -> ExitCode {
    let Some(src) = read(file) else {
        return ExitCode::FAILURE;
    };
    let png = match weft_test::render_module(&src, component, width) {
        Ok(png) => png,
        Err(e) => {
            eprintln!("{}:{e}", file.display());
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = std::fs::write(out, &png) {
        eprintln!("{}: {e}", out.display());
        return ExitCode::FAILURE;
    }
    let w = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let h = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    println!("wrote {} ({w}x{h})", out.display());
    ExitCode::SUCCESS
}

fn run(file: &Path, component: Option<&str>) -> ExitCode {
    let Some(src) = read(file) else {
        return ExitCode::FAILURE;
    };
    let app = match weft_client::App::load(&src, component) {
        Ok(app) => app,
        Err(e) => {
            eprintln!("{}:{e}", file.display());
            return ExitCode::FAILURE;
        }
    };
    match weft_client::run(&app) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("weft: {e}");
            ExitCode::FAILURE
        }
    }
}

fn test(paths: Vec<PathBuf>) -> ExitCode {
    use weft_test::Outcome;
    let (mut passed, mut failures, mut skipped) = (0, 0, 0);
    for file in files(paths) {
        let Some(src) = read(&file) else {
            failures += 1;
            continue;
        };
        let report = match weft_test::run_module(&src) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("{}:{e}", file.display());
                failures += 1;
                continue;
            }
        };
        if report.results.is_empty() {
            continue;
        }
        println!("{}", file.display());
        for r in &report.results {
            match &r.outcome {
                Outcome::Passed => {
                    passed += 1;
                    println!("  ok    {} > {}", r.component, r.name);
                }
                Outcome::Failed(msg) => {
                    failures += 1;
                    println!("  FAIL  {} > {}\n        {msg}", r.component, r.name);
                }
                Outcome::Skipped(why) => {
                    skipped += 1;
                    println!("  skip  {} > {} ({why})", r.component, r.name);
                }
            }
        }
    }
    println!("\n{passed} passed, {failures} failed, {skipped} skipped");
    if failures > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn fmt(check: bool, paths: Vec<PathBuf>) -> ExitCode {
    if paths.len() == 1 && paths[0] == Path::new("-") {
        return fmt_stdin(check);
    }
    let mut failed = false;
    for file in files(paths) {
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

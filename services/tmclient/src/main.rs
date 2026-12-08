//! Standalone `tmclient` CLI entrypoint supporting both `winit 0.30` desktop windows and
//! deterministic `--headless` verification runs (`--dir <path> [--overlay <path>] --headless [--ticks <N>] [--connect <addr>]`).

#![forbid(unsafe_code)]

use std::{env, path::PathBuf, process::ExitCode};

use tmclient::{ClientAppError, ClientLaunchOptions, TmClientEngine, WinitClientApp, scenes::ScenePhase};
use winit::event_loop::EventLoop;

const USAGE_TEXT: &str = "\
Usage: tmclient [--dir <path>] [--overlay <path>] [--headless] [--ticks <N>] [--connect <addr>]

Options:
  --dir <path>       Base game asset root directory (default: data/global)
  --overlay <path>   Optional higher-precedence asset overlay directory
  --headless         Run deterministic headless frame ticks without opening a window
  --ticks <N>        Number of ticks to execute in --headless mode (default: 1)
  --connect <addr>   Optional TMSrv TCP endpoint (e.g. 127.0.0.1:8281)
  -h, --help         Print this help message";

enum CliParseOutcome {
    Run(ClientLaunchOptions),
    Help,
}

fn parse_cli_args<I, S>(args: I) -> Result<CliParseOutcome, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut opts = ClientLaunchOptions::default();
    let mut iter = args.into_iter();
    while let Some(raw) = iter.next() {
        match raw.as_ref() {
            "-h" | "--help" => return Ok(CliParseOutcome::Help),
            "--headless" => opts.headless = true,
            "--dir" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "missing path argument after --dir".to_owned())?;
                opts.base_dir = PathBuf::from(val.as_ref());
            }
            "--overlay" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "missing path argument after --overlay".to_owned())?;
                opts.overlay_dir = Some(PathBuf::from(val.as_ref()));
            }
            "--ticks" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "missing integer argument after --ticks".to_owned())?;
                let parsed: u32 = val
                    .as_ref()
                    .parse()
                    .map_err(|_| format!("invalid --ticks count '{}'", val.as_ref()))?;
                if parsed == 0 {
                    return Err("--ticks must be >= 1".to_owned());
                }
                opts.headless_ticks = parsed;
            }
            "--connect" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "missing host:port argument after --connect".to_owned())?;
                opts.connect_addr = Some(val.as_ref().to_owned());
            }
            other => return Err(format!("unrecognized CLI flag '{other}'\n\n{USAGE_TEXT}")),
        }
    }
    Ok(CliParseOutcome::Run(opts))
}

fn phase_label(phase: &ScenePhase) -> &'static str {
    match phase {
        ScenePhase::SelectServer => "SelectServer",
        ScenePhase::SelectChar => "SelectChar",
        ScenePhase::EnterField(_) => "EnterField",
    }
}

fn run_client(opts: ClientLaunchOptions) -> Result<(), ClientAppError> {
    let mut engine = TmClientEngine::boot(&opts)?;
    if opts.headless {
        let report = engine.run_headless_ticks(opts.headless_ticks)?;
        println!(
            "tmclient headless ok: ticks={} files={} phase={} primitives={} vertices={} draw_cmds={} gpu_offscreen={} bgm_playing={}",
            report.ticks_executed,
            report.indexed_files,
            phase_label(&report.final_phase),
            report.last_draw_primitives,
            report.last_batched_vertices,
            report.last_draw_commands,
            report.offscreen_gpu_rendered,
            report.bgm_playing,
        );
        return Ok(());
    }

    let event_loop = EventLoop::new().map_err(|e| ClientAppError::Window(e.to_string()))?;
    let mut app = WinitClientApp::new(engine);
    event_loop
        .run_app(&mut app)
        .map_err(|e| ClientAppError::Window(e.to_string()))?;
    let _ = app.into_result()?;
    Ok(())
}

fn main() -> ExitCode {
    match parse_cli_args(env::args().skip(1)) {
        Ok(CliParseOutcome::Help) => {
            println!("{USAGE_TEXT}");
            ExitCode::SUCCESS
        }
        Ok(CliParseOutcome::Run(opts)) => match run_client(opts) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("tmclient error: {err}");
                ExitCode::FAILURE
            }
        },
        Err(msg) => {
            eprintln!("tmclient argument error: {msg}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parser_handles_headless_overlay_ticks_and_errors() {
        let CliParseOutcome::Run(opts) = parse_cli_args([
            "--dir",
            "data/global",
            "--overlay",
            "tmp/layer",
            "--headless",
            "--ticks",
            "5",
            "--connect",
            "127.0.0.1:8281",
        ])
        .expect("valid CLI flags") else {
            panic!("expected Run");
        };
        assert_eq!(opts.base_dir, PathBuf::from("data/global"));
        assert_eq!(opts.overlay_dir, Some(PathBuf::from("tmp/layer")));
        assert!(opts.headless);
        assert_eq!(opts.headless_ticks, 5);
        assert_eq!(opts.connect_addr.as_deref(), Some("127.0.0.1:8281"));

        assert!(matches!(parse_cli_args(["--help"]), Ok(CliParseOutcome::Help)));
        assert!(parse_cli_args(["--ticks", "0"]).is_err());
        assert!(parse_cli_args(["--unknown"]).is_err());
    }
}

//! Command-line parser and subcommand handlers (`selftest`, `plan`, `prepare`, `run`).

use std::env;
use std::fs;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use dbsrv_core::protocol::ACCOUNT_FILE_SIZE;
use dbsrv_core::protocol::account_codec::decode_account_file;
use tmsrv_core::tables::effects::EF_VOLATILE;

use crate::accounts::write_accounts;
use crate::bot::{BotOptions, STEP_TILES};
use crate::fleet::{FleetRunConfig, run_fleet};
use crate::plan::{CAMP_X, CAMP_Y, make_plans};
use crate::report::{build_report, write_report};
use crate::world::{World, latin1_cstr};

/// Parsed command-line arguments matching `tests/loadbot/Main.cpp`.
#[derive(Debug, Clone)]
pub struct CliArgs {
    pub mode: String,
    pub tree: PathBuf,
    pub run: Option<PathBuf>,
    pub report: Option<PathBuf>,
    pub count: usize,
    pub first: usize,
    pub seed: u64,
    pub duration: f64,
    pub login_rate: f64,
    pub ramp_step: usize,
    pub ramp_interval: f64,
    pub options: BotOptions,
}

fn usage() -> ExitCode {
    eprintln!(
        "uso: loadbot selftest|plan|prepare|run --tree ÁRVORE [--count N] [--seed S] [--first F]\n\
         \x20    prepare: --run DBSRV/Run\n\
         \x20    run: [--host H] [--port P] [--duration SEG] [--login-rate N] [--ramp-step N --ramp-interval SEG]\n\
         \x20         [--no-races] [--same-source] [--report arquivo.json] [--verbose]"
    );
    ExitCode::from(2)
}

/// Parses raw CLI arguments (excluding argv[0]).
pub fn parse_args<I: IntoIterator<Item = String>>(iter: I) -> Result<CliArgs, String> {
    let raw: Vec<String> = iter.into_iter().collect();
    if raw.is_empty() {
        return Err("falta subcomando".to_owned());
    }
    let mode = raw[0].clone();
    let mut tree = PathBuf::new();
    let mut run = None;
    let mut report = None;
    let mut count = 10usize;
    let mut first = 0usize;
    let mut seed = 1u64;
    let mut duration = 60.0f64;
    let mut login_rate = 5.0f64;
    let mut ramp_step = 0usize;
    let mut ramp_interval = 300.0f64;
    let mut options = BotOptions {
        host: Ipv4Addr::LOCALHOST,
        port: 8281,
        races: true,
        source_net: true,
        verbose: false,
    };

    let mut i = 1usize;
    while i < raw.len() {
        let k = raw[i].as_str();
        let mut next_val = || -> Result<String, String> {
            i += 1;
            raw.get(i).cloned().ok_or_else(|| format!("falta valor para {k}"))
        };
        match k {
            "--tree" => tree = PathBuf::from(next_val()?),
            "--run" => run = Some(PathBuf::from(next_val()?)),
            "--report" => report = Some(PathBuf::from(next_val()?)),
            "--count" => count = next_val()?.parse().map_err(|_| "count inválido".to_owned())?,
            "--first" => first = next_val()?.parse().map_err(|_| "first inválido".to_owned())?,
            "--seed" => seed = next_val()?.parse().map_err(|_| "seed inválida".to_owned())?,
            "--duration" => duration = next_val()?.parse().map_err(|_| "duration inválido".to_owned())?,
            "--login-rate" => login_rate = next_val()?.parse().map_err(|_| "login-rate inválido".to_owned())?,
            "--ramp-step" => ramp_step = next_val()?.parse().map_err(|_| "ramp-step inválido".to_owned())?,
            "--ramp-interval" => {
                ramp_interval = next_val()?.parse().map_err(|_| "ramp-interval inválido".to_owned())?;
            }
            "--host" => {
                options.host = next_val()?
                    .parse::<Ipv4Addr>()
                    .map_err(|_| "host IPv4 inválido".to_owned())?;
            }
            "--port" => options.port = next_val()?.parse().map_err(|_| "port inválido".to_owned())?,
            "--no-races" => options.races = false,
            "--same-source" => options.source_net = false,
            "--verbose" => options.verbose = true,
            other => return Err(format!("opção desconhecida: {other}")),
        }
        i += 1;
    }

    if tree.as_os_str().is_empty() || count == 0 {
        return Err("informe --tree e --count > 0".to_owned());
    }

    Ok(CliArgs {
        mode,
        tree,
        run,
        report,
        count,
        first,
        seed,
        duration,
        login_rate,
        ramp_step,
        ramp_interval,
        options,
    })
}

/// Runs the deterministic world, routing, and account generation self-test (`loadbot selftest`).
pub fn run_selftest(w: &World, tree: &Path, seed: u64) -> Result<(), String> {
    println!(
        "mundo: {} áreas de caça, {} lojas, FREEEXP {}, poção {} ({}), pergaminho {}, arma {}, avulso {}",
        w.spots.len(),
        w.shops.len(),
        w.free_exp,
        w.potion,
        w.item_name(w.potion),
        w.return_scroll,
        w.plain_weapon,
        w.junk
    );
    println!(
        "avulso: {}, arma: {}, pergaminho: {}",
        w.item_name(w.junk),
        w.item_name(w.plain_weapon),
        w.item_name(w.return_scroll)
    );
    if env::var_os("LOADBOT_LIST_POTIONS").is_some() {
        for s in &w.shops {
            for &(_, idx) in &s.items {
                if let Some(entry) = w.item_list.get(i32::from(idx))
                    && entry
                        .effects
                        .iter()
                        .any(|e| e.effect == i16::from(EF_VOLATILE) && e.value == 1)
                {
                    println!(
                        "  {} (cidade {}): {} {} preço {}",
                        s.name,
                        s.city.map_or(-1, |c| c as i32),
                        idx,
                        w.item_name(idx),
                        entry.price
                    );
                }
            }
        }
    }

    let mut failures = 0usize;
    let plans = make_plans(w, 0, 50, seed);
    for p in &plans {
        let Some(spot_idx) = p.spot else {
            println!("FALHA: {} (nível {}) sem área de caça", p.account, p.level);
            failures += 1;
            continue;
        };
        let s = &w.spots[spot_idx];
        let camp = p.level - 1 < w.free_exp;
        let (sx, sy) = if camp {
            (CAMP_X, CAMP_Y)
        } else {
            (w.cities[p.city].start_x + 7, w.cities[p.city].start_y + 7)
        };
        let route = w.route(sx, sy, s.x, s.y, p.level - 1, STEP_TILES);
        if route.is_empty() && (sx != s.x || sy != s.y) {
            println!(
                "FALHA: {} sem caminho de {},{} até {} em {},{}",
                p.account, sx, sy, s.mob, s.x, s.y
            );
            failures += 1;
        }
        for &(x, y) in &route {
            if w.forbidden(x, y, p.level - 1) && !w.forbidden(s.x, s.y, p.level - 1) {
                println!("FALHA: {} passa por casa proibida {},{}", p.account, x, y);
                failures += 1;
                break;
            }
        }
        if p.index < 10 {
            println!(
                "{}: classe {} nível {} cidade {}, caça {} (nível {}) em {},{}, {} passos{}",
                p.account,
                p.cls,
                p.level,
                w.cities[p.city].name,
                s.mob,
                s.level,
                s.x,
                s.y,
                route.len(),
                if p.daredevil { ", ousado" } else { "" }
            );
        }
    }

    let tmp = env::temp_dir().join(format!("loadbot-selftest-{}-{}", std::process::id(), seed));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).map_err(|e| format!("não criei {}: {e}", tmp.display()))?;
    write_accounts(w, &plans, tree, &tmp)?;

    let acc_path = tmp.join("account").join("L").join("LB00007");
    let raw = fs::read(&acc_path).map_err(|e| format!("conta {} não relida: {e}", acc_path.display()))?;
    if raw.len() != ACCOUNT_FILE_SIZE {
        println!(
            "FALHA: conta {} tamanho {} != {}",
            acc_path.display(),
            raw.len(),
            ACCOUNT_FILE_SIZE
        );
        failures += 1;
    } else {
        let acc = decode_account_file(&raw).map_err(|e| format!("decode_account_file: {e}"))?;
        let m = &acc.chars[0];
        let mob_name = latin1_cstr(&m.mob_name);
        if mob_name != "Lb00007" || i32::from(m.base_score.level) != plans[7].level - 1 || m.carry[0].index != w.potion
        {
            println!(
                "FALHA: conta {} com {} nível {}",
                acc_path.display(),
                mob_name,
                m.base_score.level
            );
            failures += 1;
        }
    }
    let _ = fs::remove_dir_all(&tmp);

    if failures > 0 {
        println!("selftest: FALHOU");
        Err(format!("{failures} falha(s) no selftest"))
    } else {
        println!("selftest: ok");
        Ok(())
    }
}

/// Main async CLI dispatcher.
pub async fn run_cli() -> ExitCode {
    let args = match parse_args(env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("loadbot: {e}");
            return usage();
        }
    };
    let world = match World::load(&args.tree) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("loadbot: {e}");
            return ExitCode::FAILURE;
        }
    };

    match args.mode.as_str() {
        "selftest" => match run_selftest(&world, &args.tree, args.seed) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("loadbot: {e}");
                ExitCode::FAILURE
            }
        },
        "plan" => {
            for p in make_plans(&world, args.first, args.count, args.seed) {
                let (mob, sx, sy) = p.spot.map_or(("-", 0, 0), |i| {
                    (world.spots[i].mob.as_str(), world.spots[i].x, world.spots[i].y)
                });
                println!(
                    "{} {} classe {} nível {} cidade {} par {}{} caça {} {},{}",
                    p.account,
                    p.name,
                    p.cls,
                    p.level,
                    p.city,
                    p.buddy.map_or(-1, |b| b as i32),
                    if p.daredevil { " ousado" } else { "" },
                    mob,
                    sx,
                    sy
                );
            }
            ExitCode::SUCCESS
        }
        "prepare" => {
            let Some(run_dir) = args.run.as_deref() else {
                return usage();
            };
            let plans = make_plans(&world, args.first, args.count, args.seed);
            if let Err(e) = write_accounts(&world, &plans, &args.tree, run_dir) {
                eprintln!("loadbot: {e}");
                return ExitCode::FAILURE;
            }
            println!("loadbot: {} contas em {}/account", args.count, run_dir.display());
            ExitCode::SUCCESS
        }
        "run" => {
            let cfg = FleetRunConfig {
                first: args.first,
                count: args.count,
                seed: args.seed,
                duration_secs: args.duration,
                login_rate: args.login_rate,
                ramp_step: args.ramp_step,
                ramp_interval_secs: args.ramp_interval,
                options: args.options,
            };
            let out = run_fleet(&world, &cfg).await;
            let report = build_report(&out.bots, out.elapsed_secs, args.seed);
            if let Err(e) = write_report(args.report.as_deref(), &report) {
                eprintln!("loadbot: {e}");
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}

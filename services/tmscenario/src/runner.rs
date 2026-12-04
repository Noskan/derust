//! Parallel sweep runner, `known_failures.txt` parser/differ, and summary printer (`Runner.cpp`).

use std::collections::BTreeMap;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use crate::harness::{RunReport, ScenarioEnv};
use crate::scenarios::{ALL_SCENARIOS, ScenarioEntry};
use crate::sweeps::{ALL_SWEEPS, SweepEntry};

/// CLI configuration for running scenarios or sweeps.
#[derive(Debug, Clone)]
pub struct RunnerConfig {
    pub tree: PathBuf,
    pub mixlist: Option<PathBuf>,
    pub filters: Vec<String>,
    pub jobs: usize,
    pub verbose: bool,
    pub list_only: bool,
    pub sweep: bool,
    pub known_path: Option<PathBuf>,
    pub failures_path: Option<PathBuf>,
}

/// Outcome of a single sweep execution.
#[derive(Debug)]
pub struct SweepOutcome {
    pub name: &'static str,
    pub elapsed_secs: f64,
    pub err: Option<String>,
    pub report: RunReport,
}

/// Parses `<sweep>/<case>  reason` lines from `known_failures.txt` (`#` comments ignored).
pub fn read_known_failures(path: &Path) -> Result<BTreeMap<String, String>, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("não abri {}: {e}", path.display()))?;
    let mut known = BTreeMap::new();
    let mut errors = Vec::new();

    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim_end_matches(['\r', '\n', ' ', '\t']);
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let sp = trimmed.find([' ', '\t']);
        let why = sp.and_then(|s| trimmed[s..].find(|c: char| c != ' ' && c != '\t').map(|o| s + o));
        let slash = trimmed.find('/');
        match (sp, why, slash) {
            (Some(s), Some(w), Some(sl)) if sl < s => {
                known.insert(trimmed[..s].to_owned(), trimmed[w..].to_owned());
            }
            _ => {
                errors.push(format!(
                    "{}:{}: falta o motivo, ou o caso não é <varredura>/<id>: {trimmed}",
                    path.display(),
                    idx + 1
                ));
            }
        }
    }

    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    Ok(known)
}

/// Filters and sorts registered sweeps matching `filters`.
#[must_use]
pub fn select_sweeps(filters: &[String]) -> Vec<&'static SweepEntry> {
    let mut selected: Vec<&'static SweepEntry> = ALL_SWEEPS
        .iter()
        .filter(|e| filters.is_empty() || filters.iter().any(|f| e.name.contains(f.as_str())))
        .collect();
    selected.sort_by_key(|e| e.name);
    selected
}

fn execute_with_base(
    name: &'static str,
    run: fn(&mut ScenarioEnv) -> Result<(), String>,
    base: &ScenarioEnv,
) -> SweepOutcome {
    let started = Instant::now();
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<RunReport, String> {
        let mut env = base.clone_with_seed(name);
        run(&mut env)?;
        Ok(env.report)
    }));

    let (report, err) = match result {
        Ok(Ok(rep)) => {
            let err = if rep.failures.is_empty() {
                None
            } else {
                Some(rep.failures.join("; "))
            };
            (rep, err)
        }
        Ok(Err(msg)) => (RunReport::default(), Some(msg)),
        Err(payload) => {
            let msg = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic sem mensagem".to_owned());
            (RunReport::default(), Some(format!("panic: {msg}")))
        }
    };

    SweepOutcome {
        name,
        elapsed_secs: started.elapsed().as_secs_f64(),
        err,
        report,
    }
}

/// Executes a single sweep in its own isolated read-only `TmWorld`.
pub fn execute_one_sweep(entry: &'static SweepEntry, tree: &Path, mixlist: Option<PathBuf>) -> SweepOutcome {
    match ScenarioEnv::boot(tree, mixlist, entry.name) {
        Ok(base) => execute_with_base(entry.name, entry.run, &base),
        Err(msg) => SweepOutcome {
            name: entry.name,
            elapsed_secs: 0.0,
            err: Some(msg),
            report: RunReport::default(),
        },
    }
}

/// Runs all selected sweeps with up to `cfg.jobs` threads and compares failures against `--known`.
pub fn run_sweeps(cfg: &RunnerConfig) -> Result<bool, String> {
    let selected = select_sweeps(&cfg.filters);
    if cfg.list_only {
        for e in &selected {
            println!("{}  ({})", e.name, e.file);
        }
        return Ok(true);
    }
    if !cfg.tree.join("TMSRV").join("Run").is_dir() {
        return Err(format!(
            "{} não tem TMSRV/Run (a árvore do tools/global_server_data.py build)",
            cfg.tree.display()
        ));
    }
    let known = match &cfg.known_path {
        Some(p) => read_known_failures(p)?,
        None => BTreeMap::new(),
    };
    if selected.is_empty() {
        return Err("nenhuma varredura casa com o filtro".to_owned());
    }

    let t0 = Instant::now();
    let base = Arc::new(ScenarioEnv::boot(&cfg.tree, cfg.mixlist.clone(), "base")?);
    let jobs = cfg.jobs.max(1).min(selected.len());
    println!(
        "mundo carregado em {:.1} s; {} varredura(s), {jobs} em paralelo",
        t0.elapsed().as_secs_f64(),
        selected.len()
    );

    let queue = Arc::new(Mutex::new(selected.to_vec()));
    let outcomes = Arc::new(Mutex::new(Vec::<SweepOutcome>::with_capacity(selected.len())));

    thread::scope(|s| {
        for _ in 0..jobs {
            let q = Arc::clone(&queue);
            let out = Arc::clone(&outcomes);
            let base_ref = Arc::clone(&base);
            s.spawn(move || {
                loop {
                    let next = {
                        let mut guard = q.lock().expect("queue mutex");
                        if guard.is_empty() { None } else { Some(guard.remove(0)) }
                    };
                    let Some(entry) = next else {
                        break;
                    };
                    let res = execute_with_base(entry.name, entry.run, &base_ref);
                    out.lock().expect("outcomes mutex").push(res);
                }
            });
        }
    });

    let mut finished = Arc::try_unwrap(outcomes)
        .expect("threads joined")
        .into_inner()
        .expect("mutex");
    finished.sort_by_key(|o| o.name);

    let mut passed = 0usize;
    let mut failed_names = Vec::new();
    let mut all_case_failures: BTreeMap<String, String> = BTreeMap::new();

    for o in finished {
        let prefix = format!("{}/", o.name);
        let mut fresh = Vec::new();
        let mut stale = Vec::new();
        let mut kept = 0usize;

        for (case_id, msg) in &o.report.case_failures {
            let full_id = format!("{prefix}{case_id}");
            all_case_failures.insert(full_id.clone(), msg.clone());
            if known.contains_key(&full_id) {
                kept += 1;
            } else {
                fresh.push(format!("{full_id}  {msg}"));
            }
        }
        for k in known.keys() {
            if let Some(rest) = k.strip_prefix(&prefix)
                && !o.report.case_failures.contains_key(rest)
            {
                stale.push(k.clone());
            }
        }

        let ok = o.err.is_none() && fresh.is_empty() && stale.is_empty();
        let tag = if ok { "ok   " } else { "FALHA" };
        println!(
            "{tag} {}  {:.2} s  ({} casos, {} falha(s), {kept} conhecida(s))",
            o.name,
            o.elapsed_secs,
            o.report.cases_ran,
            o.report.case_failures.len()
        );
        if let Some(err) = &o.err {
            println!("  erro: {err}");
        }
        for f in &fresh {
            println!("  nova: {f}");
        }
        for s in &stale {
            println!("  resolvida: {s} (tire do known_failures.txt)");
        }
        if !ok || cfg.verbose {
            for note in &o.report.notes {
                println!("  {note}");
            }
        }

        if ok {
            passed += 1;
        } else {
            failed_names.push(o.name);
        }
    }

    if let Some(fp) = &cfg.failures_path {
        let mut out = String::from("# falhas de caso desta rodada (tmscenario --failures)\n");
        for (id, msg) in &all_case_failures {
            out.push_str(&format!("{id}  {msg}\n"));
        }
        fs::write(fp, out).map_err(|e| format!("não gravei {}: {e}", fp.display()))?;
    }

    println!(
        "\n{passed} de {} varredura(s) ok em {:.1} s",
        selected.len(),
        t0.elapsed().as_secs_f64()
    );
    for f in &failed_names {
        println!("  falhou: {f}");
    }

    Ok(failed_names.is_empty())
}

/// Filters and sorts registered functional scenarios matching `filters`.
#[must_use]
pub fn select_scenarios(filters: &[String]) -> Vec<&'static ScenarioEntry> {
    let mut selected: Vec<&'static ScenarioEntry> = ALL_SCENARIOS
        .iter()
        .filter(|e| filters.is_empty() || filters.iter().any(|f| e.name.contains(f.as_str())))
        .collect();
    selected.sort_by_key(|e| e.name);
    selected
}

/// Executes one functional scenario in its own isolated read-only `TmWorld`.
pub fn execute_one_scenario(entry: &'static ScenarioEntry, tree: &Path, mixlist: Option<PathBuf>) -> SweepOutcome {
    match ScenarioEnv::boot(tree, mixlist, entry.name) {
        Ok(base) => execute_with_base(entry.name, entry.run, &base),
        Err(msg) => SweepOutcome {
            name: entry.name,
            elapsed_secs: 0.0,
            err: Some(msg),
            report: RunReport::default(),
        },
    }
}

/// Runs all selected functional scenarios with up to `cfg.jobs` parallel workers.
pub fn run_scenarios(cfg: &RunnerConfig) -> Result<bool, String> {
    let selected = select_scenarios(&cfg.filters);
    if cfg.list_only {
        for e in &selected {
            println!("{}  ({})", e.name, e.file);
        }
        return Ok(true);
    }
    if !cfg.tree.join("TMSRV").join("Run").is_dir() {
        return Err(format!(
            "{} não tem TMSRV/Run (a árvore do tools/global_server_data.py build)",
            cfg.tree.display()
        ));
    }
    if selected.is_empty() {
        return Err("nenhum cenário casa com o filtro".to_owned());
    }

    let t0 = Instant::now();
    let base = Arc::new(ScenarioEnv::boot(&cfg.tree, cfg.mixlist.clone(), "base")?);
    let jobs = cfg.jobs.max(1).min(selected.len());
    println!(
        "mundo carregado em {:.1} s; {} cenário(s), {jobs} em paralelo",
        t0.elapsed().as_secs_f64(),
        selected.len()
    );

    let queue = Arc::new(Mutex::new(selected.to_vec()));
    let outcomes = Arc::new(Mutex::new(Vec::<SweepOutcome>::with_capacity(selected.len())));

    thread::scope(|s| {
        for _ in 0..jobs {
            let q = Arc::clone(&queue);
            let out = Arc::clone(&outcomes);
            let base_ref = Arc::clone(&base);
            s.spawn(move || {
                loop {
                    let next = {
                        let mut guard = q.lock().expect("queue mutex");
                        if guard.is_empty() { None } else { Some(guard.remove(0)) }
                    };
                    let Some(entry) = next else {
                        break;
                    };
                    let res = execute_with_base(entry.name, entry.run, &base_ref);
                    out.lock().expect("outcomes mutex").push(res);
                }
            });
        }
    });

    let mut finished = Arc::try_unwrap(outcomes)
        .expect("threads joined")
        .into_inner()
        .expect("mutex");
    finished.sort_by_key(|o| o.name);

    let mut passed = 0usize;
    let mut failed_names = Vec::new();
    for o in finished {
        let ok = o.err.is_none();
        let tag = if ok { "ok   " } else { "FALHA" };
        println!("{tag} {}  {:.2} s", o.name, o.elapsed_secs);
        if let Some(err) = &o.err {
            println!("  erro: {err}");
        }
        if !ok || cfg.verbose {
            for note in &o.report.notes {
                println!("  {note}");
            }
        }
        if ok {
            passed += 1;
        } else {
            failed_names.push(o.name);
        }
    }

    println!(
        "\n{passed} de {} cenário(s) ok em {:.1} s",
        selected.len(),
        t0.elapsed().as_secs_f64()
    );
    for f in &failed_names {
        println!("  falhou: {f}");
    }
    Ok(failed_names.is_empty())
}

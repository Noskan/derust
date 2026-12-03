//! `tmsrv-core-cli` benchmark and differential parity runner (`--bench`, `--parity`, `--soa`).

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let mut parity = false;
    let mut soa = false;
    let mut slice2 = false;
    let mut slice3 = false;
    let mut slice4 = false;
    let mut slice5 = false;
    let mut slice6 = false;
    let mut slice7 = false;
    let mut slice8 = false;
    let mut slice9 = false;
    let mut slice10 = false;
    let mut slice11 = false;
    let mut slice12 = false;
    let mut slice13 = false;
    let mut slice14 = false;
    let mut slice15 = false;
    let mut slice16 = false;
    let mut slice17 = false;
    let mut slice18 = false;
    let mut slice19 = false;
    let mut slice20 = false;
    let mut slice21 = false;
    let mut tree: Option<PathBuf> = None;
    let mut nums: Vec<usize> = Vec::new();
    for arg in args.iter().skip(1) {
        match arg.as_str() {
            "--parity" => parity = true,
            "--bench" => parity = false,
            "--soa" => soa = true,
            "--slice2" => slice2 = true,
            "--slice3" => slice3 = true,
            "--slice4" => slice4 = true,
            "--slice5" => slice5 = true,
            "--slice6" => slice6 = true,
            "--slice7" => slice7 = true,
            "--slice8" => slice8 = true,
            "--slice9" => slice9 = true,
            "--slice10" => slice10 = true,
            "--slice11" => slice11 = true,
            "--slice12" => slice12 = true,
            "--slice13" => slice13 = true,
            "--slice14" => slice14 = true,
            "--slice15" => slice15 = true,
            "--slice16" => slice16 = true,
            "--slice17" => slice17 = true,
            "--slice18" => slice18 = true,
            "--slice19" => slice19 = true,
            "--slice20" => slice20 = true,
            "--slice21" => slice21 = true,
            other => {
                if let Ok(n) = other.parse::<usize>() {
                    nums.push(n);
                } else if (slice2
                    || slice3
                    || slice4
                    || slice5
                    || slice6
                    || slice7
                    || slice8
                    || slice9
                    || slice10
                    || slice11
                    || slice12
                    || slice13
                    || slice14
                    || slice15
                    || slice16
                    || slice17
                    || slice18
                    || slice19
                    || slice20
                    || slice21)
                    && tree.is_none()
                    && !other.starts_with('-')
                {
                    tree = Some(PathBuf::from(other));
                } else {
                    eprintln!("unknown argument: {other}");
                    return ExitCode::FAILURE;
                }
            }
        }
    }

    let (digests, combined, ms) = if slice2 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice2");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice2::Slice2GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let ops = nums.get(1).copied().unwrap_or(320);
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice2::run_workload_slice2(seeds, ops, &data, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice3 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice3");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice3::Slice3GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(2);
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice3::run_workload_slice3(seeds, reps, &data, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice4 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice4");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice4::Slice4GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(2);
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice4::run_workload_slice4(seeds, reps, &data, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice5 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice5");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice5::Slice5GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(2);
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice5::run_workload_slice5(seeds, reps, &data, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice6 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice6");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice6::Slice6GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(1);
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice6::run_workload_slice6(seeds, reps, &data, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice7 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice7");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice7::Slice7GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(1);
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice7::run_workload_slice7(seeds, reps, &data, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice8 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice8");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice8::Slice8GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(1);
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice8::run_workload_slice8(seeds, reps, &data, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice9 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice9");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice9::Slice9GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(1) as u32;
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice9::run_workload_slice9(&data, seeds, reps, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice10 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice10");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice10::Slice10GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(1) as u32;
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice10::run_workload_slice10(&data, seeds, reps, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice11 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice11");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice11::Slice11GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(1) as u32;
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice11::run_workload_slice11(&data, seeds, reps, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice12 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice12");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice12::Slice12GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(1) as u32;
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice12::run_workload_slice12(&data, seeds, reps, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice13 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice13");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice13::Slice13GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(1) as u32;
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice13::run_workload_slice13(&data, seeds, reps, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice14 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice14");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice14::Slice14GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(1) as u32;
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice14::run_workload_slice14(&data, seeds, reps, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice15 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice15");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice15::Slice15GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(1) as u32;
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice15::run_workload_slice15(&data, seeds, reps, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice16 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice16");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice16::Slice16GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(1) as u32;
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice16::run_workload_slice16(&data, seeds, reps, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice17 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice17");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice17::Slice17GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(1) as u32;
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice17::run_workload_slice17(&data, seeds, reps, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice18 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice18");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice18::Slice18GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(1) as u32;
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice18::run_workload_slice18(&data, seeds, reps, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice19 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice19");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice19::Slice19GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(1) as u32;
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice19::run_workload_slice19(&data, seeds, reps, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice20 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice20");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice20::Slice20GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(1) as u32;
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice20::run_workload_slice20(&data, seeds, reps, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else if slice21 {
        let Some(tree_path) = tree else {
            eprintln!("missing <game_tree_path> for --slice21");
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::workload_slice21::Slice21GameData::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let reps = nums.get(1).copied().unwrap_or(1) as u32;
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::workload_slice21::run_workload_slice21(&data, seeds, reps, soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    } else {
        let seeds = nums.first().copied().unwrap_or(100) as u32;
        let ops = nums.get(1).copied().unwrap_or(1400);
        let t0 = Instant::now();
        let (d, c) = if soa {
            tmsrv_core::workload::run_workload_soa(seeds, ops)
        } else {
            tmsrv_core::workload::run_workload(seeds, ops)
        };
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    };

    if parity {
        for (seed, d) in digests.iter().enumerate() {
            println!("DIGEST {seed} {d:016x}");
        }
    }
    println!("COMBINED {combined:016x}");
    println!("TIME_MS {ms:.2}");
    ExitCode::SUCCESS
}

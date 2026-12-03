//! `tmsrv-core-cli` benchmark and differential parity runner (`--bench`, `--parity`, `--soa`).

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

macro_rules! run_legacy_slice {
    ($slice:expr, $tree:expr, $nums:expr, $soa:expr, $mod:ident, $data:ident, $run:ident, $def_rep:expr) => {{
        let Some(tree_path) = $tree else {
            eprintln!("missing <game_tree_path> for --slice{}", $slice);
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::$mod::$data::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = $nums.first().copied().unwrap_or(100) as u32;
        let reps = $nums.get(1).copied().unwrap_or($def_rep);
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::$mod::$run(seeds, reps, &data, $soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    }};
}

macro_rules! run_modern_slice {
    ($slice:expr, $tree:expr, $nums:expr, $soa:expr, $mod:ident, $data:ident, $run:ident) => {{
        let Some(tree_path) = $tree else {
            eprintln!("missing <game_tree_path> for --slice{}", $slice);
            return ExitCode::FAILURE;
        };
        let Ok(data) = tmsrv_core::$mod::$data::load_game_tree(&tree_path) else {
            eprintln!("failed to load game tree: {}", tree_path.display());
            return ExitCode::FAILURE;
        };
        let seeds = $nums.first().copied().unwrap_or(100) as u32;
        let reps = $nums.get(1).copied().unwrap_or(1) as u32;
        let t0 = Instant::now();
        let (d, c) = tmsrv_core::$mod::$run(&data, seeds, reps, $soa);
        (d, c, t0.elapsed().as_secs_f64() * 1000.0)
    }};
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let mut parity = false;
    let mut soa = false;
    let mut slice: u8 = 0;
    let mut tree: Option<PathBuf> = None;
    let mut nums: Vec<usize> = Vec::new();
    for arg in args.iter().skip(1) {
        match arg.as_str() {
            "--parity" => parity = true,
            "--bench" => parity = false,
            "--soa" => soa = true,
            "--slice2" => slice = 2,
            "--slice3" => slice = 3,
            "--slice4" => slice = 4,
            "--slice5" => slice = 5,
            "--slice6" => slice = 6,
            "--slice7" => slice = 7,
            "--slice8" => slice = 8,
            "--slice9" => slice = 9,
            "--slice10" => slice = 10,
            "--slice11" => slice = 11,
            "--slice12" => slice = 12,
            "--slice13" => slice = 13,
            "--slice14" => slice = 14,
            "--slice15" => slice = 15,
            "--slice16" => slice = 16,
            "--slice17" => slice = 17,
            "--slice18" => slice = 18,
            "--slice19" => slice = 19,
            "--slice20" => slice = 20,
            "--slice21" => slice = 21,
            "--slice22" => slice = 22,
            "--slice23" => slice = 23,
            "--slice24" => slice = 24,
            "--slice25" => slice = 25,
            "--slice26" => slice = 26,
            other => {
                if let Ok(n) = other.parse::<usize>() {
                    nums.push(n);
                } else if slice >= 2 && tree.is_none() && !other.starts_with('-') {
                    tree = Some(PathBuf::from(other));
                } else {
                    eprintln!("unknown argument: {other}");
                    return ExitCode::FAILURE;
                }
            }
        }
    }

    let (digests, combined, ms) = match slice {
        2 => run_legacy_slice!(
            2,
            tree,
            nums,
            soa,
            workload_slice2,
            Slice2GameData,
            run_workload_slice2,
            320
        ),
        3 => run_legacy_slice!(
            3,
            tree,
            nums,
            soa,
            workload_slice3,
            Slice3GameData,
            run_workload_slice3,
            2
        ),
        4 => run_legacy_slice!(
            4,
            tree,
            nums,
            soa,
            workload_slice4,
            Slice4GameData,
            run_workload_slice4,
            2
        ),
        5 => run_legacy_slice!(
            5,
            tree,
            nums,
            soa,
            workload_slice5,
            Slice5GameData,
            run_workload_slice5,
            2
        ),
        6 => run_legacy_slice!(
            6,
            tree,
            nums,
            soa,
            workload_slice6,
            Slice6GameData,
            run_workload_slice6,
            1
        ),
        7 => run_legacy_slice!(
            7,
            tree,
            nums,
            soa,
            workload_slice7,
            Slice7GameData,
            run_workload_slice7,
            1
        ),
        8 => run_legacy_slice!(
            8,
            tree,
            nums,
            soa,
            workload_slice8,
            Slice8GameData,
            run_workload_slice8,
            1
        ),
        9 => run_modern_slice!(9, tree, nums, soa, workload_slice9, Slice9GameData, run_workload_slice9),
        10 => run_modern_slice!(
            10,
            tree,
            nums,
            soa,
            workload_slice10,
            Slice10GameData,
            run_workload_slice10
        ),
        11 => run_modern_slice!(
            11,
            tree,
            nums,
            soa,
            workload_slice11,
            Slice11GameData,
            run_workload_slice11
        ),
        12 => run_modern_slice!(
            12,
            tree,
            nums,
            soa,
            workload_slice12,
            Slice12GameData,
            run_workload_slice12
        ),
        13 => run_modern_slice!(
            13,
            tree,
            nums,
            soa,
            workload_slice13,
            Slice13GameData,
            run_workload_slice13
        ),
        14 => run_modern_slice!(
            14,
            tree,
            nums,
            soa,
            workload_slice14,
            Slice14GameData,
            run_workload_slice14
        ),
        15 => run_modern_slice!(
            15,
            tree,
            nums,
            soa,
            workload_slice15,
            Slice15GameData,
            run_workload_slice15
        ),
        16 => run_modern_slice!(
            16,
            tree,
            nums,
            soa,
            workload_slice16,
            Slice16GameData,
            run_workload_slice16
        ),
        17 => run_modern_slice!(
            17,
            tree,
            nums,
            soa,
            workload_slice17,
            Slice17GameData,
            run_workload_slice17
        ),
        18 => run_modern_slice!(
            18,
            tree,
            nums,
            soa,
            workload_slice18,
            Slice18GameData,
            run_workload_slice18
        ),
        19 => run_modern_slice!(
            19,
            tree,
            nums,
            soa,
            workload_slice19,
            Slice19GameData,
            run_workload_slice19
        ),
        20 => run_modern_slice!(
            20,
            tree,
            nums,
            soa,
            workload_slice20,
            Slice20GameData,
            run_workload_slice20
        ),
        21 => run_modern_slice!(
            21,
            tree,
            nums,
            soa,
            workload_slice21,
            Slice21GameData,
            run_workload_slice21
        ),
        22 => run_modern_slice!(
            22,
            tree,
            nums,
            soa,
            workload_slice22,
            Slice22GameData,
            run_workload_slice22
        ),
        23 => run_modern_slice!(
            23,
            tree,
            nums,
            soa,
            workload_slice23,
            Slice23GameData,
            run_workload_slice23
        ),
        24 => run_modern_slice!(
            24,
            tree,
            nums,
            soa,
            workload_slice24,
            Slice24GameData,
            run_workload_slice24
        ),
        25 => run_modern_slice!(
            25,
            tree,
            nums,
            soa,
            workload_slice25,
            Slice25GameData,
            run_workload_slice25
        ),
        26 => run_modern_slice!(
            26,
            tree,
            nums,
            soa,
            workload_slice26,
            Slice26GameData,
            run_workload_slice26
        ),
        _ => {
            let seeds = nums.first().copied().unwrap_or(100) as u32;
            let ops = nums.get(1).copied().unwrap_or(1400);
            let t0 = Instant::now();
            let (d, c) = if soa {
                tmsrv_core::workload::run_workload_soa(seeds, ops)
            } else {
                tmsrv_core::workload::run_workload(seeds, ops)
            };
            (d, c, t0.elapsed().as_secs_f64() * 1000.0)
        }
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

//! Safe TMSrv bootstrap and operator command registration (`server/tmsrv/core/Main.cpp`).

use crate::loaders::{next_ws_token, parse_c_int_bytes};
use crate::systems::runtime_soa::RuntimeSoA;
use crate::systems::runtime_state::{
    DB_SERVER_PORT, GAME_PORT, IDC_EXIT, IDC_MOBRELOAD, IDC_READGAMECONFIG, IDC_READGUILD, IDC_READGUILDNAME,
    IDC_REBOOT, IDC_SAVEALL, KEFRA_MOB_END, KEFRA_MOB_INITIAL, NET_ACCEPT, NET_READBILL, NET_READDB, RuntimeContext,
    ServerRuntimeSink, TIMER_MIN, TIMER_SEC,
};
use crate::systems::server_config::{read_config, read_level_item_config};
use crate::systems::server_logs::{start_chat_log, start_log, write_server_log};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::{KEFRA_BOSS, MAX_SERVERGROUP, MAX_SERVERNUMBER};

/// Registers all 7 TMSrv operator commands (`Main.cpp::RegisterCommands`).
pub fn register_operator_commands(sink: &mut dyn ServerRuntimeSink) {
    sink.w2_loop_add_command(IDC_EXIT, "Exit");
    sink.w2_loop_add_command(IDC_MOBRELOAD, "ReloadMob");
    sink.w2_loop_add_command(IDC_REBOOT, "Reboot");
    sink.w2_loop_add_command(IDC_SAVEALL, "SaveAll");
    sink.w2_loop_add_command(IDC_READGUILD, "ReadGuild");
    sink.w2_loop_add_command(IDC_READGUILDNAME, "ReadGuildName");
    sink.w2_loop_add_command(IDC_READGAMECONFIG, "ReadGameConfig");
}

/// Safely parses dotted IPv4 address bytes into 4 octets (`sscanf("%d.%d.%d.%d")`).
#[must_use]
pub fn parse_ipv4_c_str(raw: &[u8]) -> ([u8; 32], usize, [u8; 4]) {
    let (tok, _) = next_ws_token(raw);
    let mut name = [0u8; 32];
    let n = tok.len().min(31);
    name[..n].copy_from_slice(&tok[..n]);

    let mut octets = [0u8; 4];
    let mut s = &name[..n];
    for dst in &mut octets {
        let seg = if let Some(dot) = s.iter().position(|&b| b == b'.') {
            let head = &s[..dot];
            s = &s[dot + 1..];
            head
        } else {
            let tail = s;
            s = &[];
            tail
        };
        if seg.is_empty() {
            break;
        }
        *dst = parse_c_int_bytes(seg) as u8;
    }
    (name, n, octets)
}

fn copy_cstr32(dst: &mut [u8; 32], src: &[u8]) {
    dst.fill(0);
    let trimmed = cstr_bytes(src);
    let n = trimmed.len().min(31);
    dst[..n].copy_from_slice(&trimmed[..n]);
}

fn parse_biserver_txt(raw: &[u8]) -> ([u8; 32], i32) {
    let (host, r0) = next_ws_token(raw);
    let (port_tok, _) = next_ws_token(r0);
    let mut addr = [0u8; 32];
    let n = host.len().min(31);
    addr[..n].copy_from_slice(&host[..n]);
    let port = if port_tok.is_empty() {
        0
    } else {
        parse_c_int_bytes(port_tok)
    };
    (addr, port)
}

fn boot_inner(ctx: &mut RuntimeContext<'_>, mut soa: Option<&mut RuntimeSoA>, sink: &mut dyn ServerRuntimeSink) -> i32 {
    let soa_fast = soa.is_some();
    sink.w2_loop_init();
    register_operator_commands(sink);
    sink.base_init_module_dir();
    sink.base_initialize_hit_rate();

    start_log(ctx, sink);
    start_chat_log(ctx, sink);

    ctx.state.reset_boot_tables();
    read_config(ctx, sink, soa_fast);
    read_level_item_config(ctx, sink);
    ctx.state.config_ready = 1;

    sink.reboot();
    sink.set_castle_door(1);

    let localip_raw = sink.read_text_file("localip.txt");
    let (name_buf, name_len, local_ip) = match &localip_raw {
        Some(raw) => parse_ipv4_c_str(raw),
        None => {
            sink.server_alert("Não foi possivel encontrar o arquivo LocalIP.txt", "Erro ao iniciar");
            ([0u8; 32], 0usize, [0u8; 4])
        }
    };
    ctx.state.local_ip = local_ip;
    let local_name = &name_buf[..name_len];

    ctx.state.db_server_addr = [0u8; 32];
    for g in 0..MAX_SERVERGROUP {
        for s in 1..MAX_SERVERNUMBER {
            if let Some(entry) = ctx.state.server_list.get(g, s)
                && !local_name.is_empty()
                && entry == local_name
            {
                if let Some(db_addr) = ctx.state.server_list.get(g, 0) {
                    let db_copy = db_addr.to_vec();
                    copy_cstr32(&mut ctx.state.db_server_addr, &db_copy);
                }
                ctx.state.server_group = g as i32;
                ctx.state.server_index = (s as i32) - 1;
                break;
            }
        }
    }

    if ctx.state.db_server_addr[0] == 0 {
        sink.server_alert(
            "Não foi possivel pegar o ServerGroup. LocalIP.txt / ServerList.txt",
            "Erro ao iniciar",
        );
        return 1;
    }

    ctx.state.db_server_port = DB_SERVER_PORT;
    let ip_word = i32::from_le_bytes(ctx.state.local_ip);
    sink.set_max_send_buffer(16 * 1024 * 1024);
    let db_addr = cstr_bytes(&ctx.state.db_server_addr).to_vec();
    let db_ret = sink.connect_db_server(&db_addr, DB_SERVER_PORT, ip_word, NET_READDB);
    if db_ret == 0 {
        write_server_log(
            ctx,
            soa.as_deref_mut(),
            sink,
            b"erro, N\xc3\xa3o foi possivel se conectar a DBServer",
            b"-system",
            0,
        );
        sink.server_alert("Não foi possivel se conectar a DBServer", "Erro ao iniciar");
        return 0;
    }

    ctx.state.num_server_in_group = ctx.state.count_group_servers();
    if db_addr == b"192.168.0.153" {
        ctx.state.test_server = 1;
    }
    if db_addr == b"192.168.0.50" {
        ctx.state.local_server = 1;
    }

    if let Some(bi_raw) = sink.read_text_file("biserver.txt") {
        let (bi_addr, bi_port) = parse_biserver_txt(&bi_raw);
        ctx.state.bill_server_addr = bi_addr;
        ctx.state.bill_server_port = bi_port;
    }

    if ctx.state.config.billing > 0 {
        let bi_host = cstr_bytes(&ctx.state.bill_server_addr).to_vec();
        let bi_port = ctx.state.bill_server_port;
        let bi_ret = sink.connect_bill_server(&bi_host, bi_port, ip_word, NET_READBILL);
        if bi_ret == 0 {
            write_server_log(
                ctx,
                soa,
                sink,
                b"erro, N\xc3\xa3o foi possivel se conectar na BIServer",
                b"-system",
                0,
            );
            ctx.state.config.billing = 0;
        } else {
            sink.send_billing2(4);
        }
    }

    sink.set_coloseum_door(1);
    sink.set_coloseum_door2(3);
    ctx.state.fail_account = Default::default();
    ctx.state.current_time = sink.tick_count();

    sink.read_files_ctor();
    sink.read_castle_quest();
    sink.tm_metrics_init();
    sink.w2_loop_set_timer(TIMER_SEC, 500);
    sink.w2_loop_set_timer(TIMER_MIN, 12_000);
    ctx.listen_sock_fd = 50;
    sink.start_listen(ip_word, GAME_PORT, NET_ACCEPT);
    sink.guild_zone_report();

    if ctx.state.config.kefra_live == 0 {
        for k in KEFRA_MOB_INITIAL..KEFRA_MOB_END {
            sink.generate_mob(k, 0, 0);
        }
        sink.generate_mob(KEFRA_BOSS, 0, 0);
    }

    sink.w2_loop_run()
}

/// Executes the TMSrv boot sequence in scalar mode (`Main.cpp::main`).
pub fn run_tmsrv_boot(ctx: &mut RuntimeContext<'_>, sink: &mut dyn ServerRuntimeSink) -> i32 {
    boot_inner(ctx, None, sink)
}

/// Executes the TMSrv boot sequence using `RuntimeSoA` & fast formatters (`Main.cpp::main`).
pub fn run_tmsrv_boot_soa(ctx: &mut RuntimeContext<'_>, soa: &mut RuntimeSoA, sink: &mut dyn ServerRuntimeSink) -> i32 {
    boot_inner(ctx, Some(soa), sink)
}

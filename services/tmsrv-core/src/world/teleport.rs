//! Portal teleportation router (`GetFunc.cpp::GetTeleportPosition`).

use dbsrv_core::prng::W2Rng;

/// World flags consulted by portal rules (`GetFunc.cpp:661-903`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TeleportContext {
    pub rvr_state: i32,
    pub clan: u8,
    pub equip13_index: i16,
    pub kefra_live: i32,
    pub kefra_ticket: i16,
}

/// Destination coordinates and gold toll returned by [`get_teleport_position`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TeleportOutcome {
    pub x: i32,
    pub y: i32,
    pub charge: i32,
    pub new_kefra_ticket: i16,
    pub consumed_kefra_ticket: bool,
}

#[inline]
fn jitter(rng: &mut W2Rng, modulo: i32) -> i32 {
    i32::from(rng.next_u16()) % modulo
}

/// Resolves deterministic portal destination, fee, and Kefra ticket state (`GetFunc.cpp:661-903`).
#[must_use]
pub fn get_teleport_position(x: i32, y: i32, ctx: TeleportContext, rng: &mut W2Rng) -> TeleportOutcome {
    let xv = x & !3;
    let yv = y & !3;
    let mut out = TeleportOutcome {
        x,
        y,
        charge: 0,
        new_kefra_ticket: ctx.kefra_ticket,
        consumed_kefra_ticket: false,
    };

    match (xv, yv) {
        (2116, 2100) => {
            out.x = 1044 + jitter(rng, 3);
            out.y = 1724 + jitter(rng, 3);
            out.charge = 700;
        }
        (2480, 1716) => {
            out.x = 1044 + jitter(rng, 3);
            out.y = 1716 + jitter(rng, 3);
            out.charge = 700;
        }
        (2456, 2016) => {
            out.x = 1044 + jitter(rng, 3);
            out.y = 1708 + jitter(rng, 3);
            out.charge = 700;
        }
        (1044, 1724) => {
            out.x = 2116 + jitter(rng, 3);
            out.y = 2100 + jitter(rng, 3);
        }
        (1044, 1716) => {
            out.x = 2480 + jitter(rng, 3);
            out.y = 1716 + jitter(rng, 3);
        }
        (1044, 1708) => {
            out.x = 2456 + jitter(rng, 3);
            out.y = 2016 + jitter(rng, 3);
        }
        (1048, 1764) => {
            out.x = 1100 + jitter(rng, 3);
            out.y = 1712 + jitter(rng, 3);
        }
        (1052, 1708) => {
            out.x = 3650 + jitter(rng, 3);
            out.y = 3110 + jitter(rng, 3);
        }
        (2140, 2068) => {
            out.x = 2588 + jitter(rng, 3);
            out.y = 2096 + jitter(rng, 3);
        }
        (2468, 1716) => {
            out.x = 2248 + jitter(rng, 3);
            out.y = 1556 + jitter(rng, 3);
        }
        (2364, 2284) => {
            out.x = 144 + jitter(rng, 3);
            out.y = 3788 + jitter(rng, 3);
        }
        (144, 3788) => {
            out.x = 2364 + jitter(rng, 3);
            out.y = 2284 + jitter(rng, 3);
        }
        (2668, 2156) => {
            out.x = 148 + jitter(rng, 2);
            out.y = 3774 + jitter(rng, 2);
        }
        (144, 3772) => {
            out.x = 2668 + jitter(rng, 3);
            out.y = 2156 + jitter(rng, 3);
        }
        (148, 3780) | (144, 3780) => {
            out.x = 1004 + jitter(rng, 3);
            out.y = 4028 + jitter(rng, 3);
        }
        (1004, 4028) => {
            out.x = 148 + jitter(rng, 3);
            out.y = 3780 + jitter(rng, 3);
        }
        (408, 4072) => {
            out.x = 1004 + jitter(rng, 3);
            out.y = 4064 + jitter(rng, 3);
        }
        (1004, 4064) => {
            out.x = 408 + jitter(rng, 3);
            out.y = 4072 + jitter(rng, 3);
        }
        (744, 3820) => {
            out.x = 1004 + jitter(rng, 3);
            out.y = 3992 + jitter(rng, 3);
        }
        (1004, 3992) => {
            out.x = 744 + jitter(rng, 3);
            out.y = 3820 + jitter(rng, 3);
        }
        (680, 4076) => {
            out.x = 916 + jitter(rng, 3);
            out.y = 3820 + jitter(rng, 3);
        }
        (916, 3820) => {
            out.x = 680 + jitter(rng, 3);
            out.y = 4076 + jitter(rng, 3);
        }
        (876, 3872) => {
            out.x = 932 + jitter(rng, 3);
            out.y = 3820 + jitter(rng, 3);
        }
        (932, 3820) => {
            out.x = 876 + jitter(rng, 3);
            out.y = 3872 + jitter(rng, 3);
        }
        (188, 188) => {
            out.x = 2548 + jitter(rng, 3);
            out.y = 1740 + jitter(rng, 3);
        }
        (2548, 1740) => {
            if ctx.equip13_index == 3916 {
                out.x = 2281 + jitter(rng, 3);
                out.y = 3688 + jitter(rng, 3);
            }
        }
        (1824, 1772) => {
            out.x = 1172 + jitter(rng, 3);
            out.y = 4080 + jitter(rng, 3);
        }
        (1172, 4080) => {
            out.x = 1824 + jitter(rng, 3);
            out.y = 1772 + jitter(rng, 3);
        }
        (1516, 3996) => {
            out.x = 1304 + jitter(rng, 3);
            out.y = 3816 + jitter(rng, 3);
        }
        (1304, 3816) => {
            out.x = 1516 + jitter(rng, 3);
            out.y = 3996 + jitter(rng, 3);
        }
        (2452, 1716) => {
            out.x = 1969 + jitter(rng, 3);
            out.y = 1711 + jitter(rng, 3);
        }
        (2452, 1988) => {
            out.x = 1989 + jitter(rng, 3);
            out.y = 1755 + jitter(rng, 3);
        }
        (3648, 3108) => {
            out.x = 1054 + jitter(rng, 3);
            out.y = 1710 + jitter(rng, 3);
        }
        (1056, 1724) => {
            if ctx.rvr_state == 2 {
                if ctx.clan == 7 {
                    out.x = 1061 + jitter(rng, 3);
                    out.y = 2129 + jitter(rng, 3);
                } else if ctx.clan == 8 {
                    out.x = 1237 + jitter(rng, 3);
                    out.y = 1966 + jitter(rng, 3);
                }
            } else {
                out.x = 1164 + jitter(rng, 3);
                out.y = 1720 + jitter(rng, 3);
            }
        }
        (2364, 3892) if ctx.kefra_ticket > 0 => {
            out.new_kefra_ticket = ctx.kefra_ticket - 1;
            out.consumed_kefra_ticket = true;
            out.x = 2364 + jitter(rng, 3);
            out.y = 3906 + jitter(rng, 3);
        }
        (2364, 3924) if ctx.kefra_live != 0 => {
            out.x = 3250 + jitter(rng, 3);
            out.y = 1703 + jitter(rng, 3);
        }
        (1312, 1900) => {
            out.x = 2366 + jitter(rng, 2);
            out.y = 4073 + jitter(rng, 2);
        }
        (2364, 4072) => {
            out.x = 1314 + jitter(rng, 2);
            out.y = 1900 + jitter(rng, 2);
        }
        _ => {}
    }

    out
}

//! Exact 1x1 A* and 4x4 forbidden-zone-safe route planner matching `TMSrv` movement checks.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use tmsrv_core::tables::{MAX_GRIDX, MAX_GRIDY, MH};

use crate::world::{CELL_SIZE, CELLS_PER_AXIS, World};

impl World {
    /// Plans a sequence of waypoints from `(x0, y0)` to `(x1, y1)` separated by at most `step`
    /// tiles, avoiding forbidden zones for `level`.
    #[must_use]
    pub fn route(&self, x0: i32, y0: i32, x1: i32, y1: i32, level: i32, step: i32) -> Vec<(i32, i32)> {
        let max_x = MAX_GRIDX as i32 - 2;
        let max_y = MAX_GRIDY as i32 - 2;
        let sx0 = x0.clamp(1, max_x);
        let sy0 = y0.clamp(1, max_y);
        let (mut gx, mut gy) = (x1.clamp(1, max_x), y1.clamp(1, max_y));

        if !self.walkable_tile(gx, gy) {
            'snap: for r in 1i32..=6 {
                for dy in -r..=r {
                    for dx in -r..=r {
                        if dx.abs().max(dy.abs()) == r
                            && self.walkable_tile(gx + dx, gy + dy)
                            && !self.forbidden(gx + dx, gy + dy, level)
                        {
                            gx += dx;
                            gy += dy;
                            break 'snap;
                        }
                    }
                }
            }
        }
        if sx0 == gx && sy0 == gy {
            return Vec::new();
        }

        let dist = (gx - sx0).abs().max((gy - sy0).abs());
        if self.walkable_tile(sx0, sy0)
            && dist <= 20
            && let Some(path) = self.fast_route_short(sx0, sy0, gx, gy, level)
        {
            return self.compress_path(&path, step);
        }

        if let Some(path) = self.astar_exact(sx0, sy0, gx, gy, level, dist) {
            return self.compress_path(&path, step);
        }

        self.coarse_fallback(x0, y0, x1, y1, level, step)
    }

    #[inline]
    fn walkable_tile(&self, x: i32, y: i32) -> bool {
        if x < 1 || y < 1 || x >= MAX_GRIDX as i32 - 1 || y >= MAX_GRIDY as i32 - 1 {
            return false;
        }
        self.heights.get(x, y).is_some_and(|h| h != 127)
    }

    #[inline]
    fn tile_height(&self, x: i32, y: i32) -> i32 {
        i32::from(self.heights.get(x, y).unwrap_or(127))
    }

    fn compress_path(&self, path: &[(i32, i32)], step: i32) -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        let mut cur = 0usize;
        let step_u = step.max(1) as usize;
        while cur + 1 < path.len() {
            let mut best = cur + 1;
            let limit = (path.len() - 1).min(cur + step_u);
            for k in (cur + 2..=limit).rev() {
                let (mut rx, mut ry) = path[k];
                let (ok, _) = self
                    .heights
                    .compute_route(path[cur].0, path[cur].1, &mut rx, &mut ry, step, MH);
                if ok && rx == path[k].0 && ry == path[k].1 {
                    best = k;
                    break;
                }
            }
            out.push(path[best]);
            cur = best;
        }
        out
    }

    fn fast_route_short(&self, sx0: i32, sy0: i32, gx: i32, gy: i32, level: i32) -> Option<Vec<(i32, i32)>> {
        let (mut rx, mut ry) = (gx, gy);
        let (moved, route) = self.heights.compute_route(sx0, sy0, &mut rx, &mut ry, 20, MH);
        if !moved || rx != gx || ry != gy {
            return None;
        }
        let mut path = Vec::with_capacity(24);
        path.push((sx0, sy0));
        let (mut px, mut py) = (sx0, sy0);
        for &b in &route {
            if b == 0 {
                break;
            }
            if !(b'1'..=b'9').contains(&b) {
                return None;
            }
            let code = i32::from(b - b'1');
            px += (code % 3) - 1;
            py += (code / 3) - 1;
            if self.forbidden(px, py, level) && !(px == gx && py == gy) {
                return None;
            }
            path.push((px, py));
        }
        (px == gx && py == gy).then_some(path)
    }

    fn astar_exact(&self, sx0: i32, sy0: i32, gx: i32, gy: i32, level: i32, dist: i32) -> Option<Vec<(i32, i32)>> {
        let margin = (dist / 2 + 48).clamp(64, 224);
        let min_x = (sx0.min(gx) - margin).max(1);
        let max_x = (sx0.max(gx) + margin).min(MAX_GRIDX as i32 - 2);
        let min_y = (sy0.min(gy) - margin).max(1);
        let max_y = (sy0.max(gy) + margin).min(MAX_GRIDY as i32 - 2);
        let w = (max_x - min_x + 1) as usize;
        let h = (max_y - min_y + 1) as usize;

        let mut cost = vec![i32::MAX; w * h];
        let mut from = vec![usize::MAX; w * h];
        let mut open: BinaryHeap<Reverse<(i32, usize)>> = BinaryHeap::new();

        let heur = |idx: usize| -> i32 {
            let x = min_x + (idx % w) as i32;
            let y = min_y + (idx / w) as i32;
            let dx = (x - gx).abs();
            let dy = (y - gy).abs();
            10 * dx.max(dy) + 4 * dx.min(dy)
        };

        let start = ((sy0 - min_y) as usize) * w + ((sx0 - min_x) as usize);
        let goal = ((gy - min_y) as usize) * w + ((gx - min_x) as usize);
        cost[start] = 0;
        open.push(Reverse((heur(start), start)));

        let mut expanded = 0usize;
        while let Some(Reverse((f, c))) = open.pop() {
            if expanded >= 250_000 {
                break;
            }
            if c == goal {
                break;
            }
            if f - heur(c) > cost[c] {
                continue;
            }
            expanded += 1;
            let x = min_x + (c % w) as i32;
            let y = min_y + (c / w) as i32;
            let hc = self.tile_height(x, y);

            for dy in -1..=1 {
                for dx in -1..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = x + dx;
                    let ny = y + dy;
                    if nx < min_x || nx > max_x || ny < min_y || ny > max_y {
                        continue;
                    }
                    let hn = self.tile_height(nx, ny);
                    if hn == 127 {
                        continue;
                    }
                    if self.forbidden(nx, ny, level) && !(nx == gx && ny == gy) {
                        continue;
                    }
                    if !(x == sx0 && y == sy0 && hc == 127) {
                        if (hn - hc).abs() >= MH {
                            continue;
                        }
                        if dx != 0 && dy != 0 {
                            let hh = self.tile_height(nx, y);
                            let hv = self.tile_height(x, ny);
                            let ok_h = hh != 127 && (hh - hc).abs() < MH;
                            let ok_v = hv != 127 && (hv - hc).abs() < MH;
                            if !ok_h && !ok_v {
                                continue;
                            }
                        }
                    }
                    let n = ((ny - min_y) as usize) * w + ((nx - min_x) as usize);
                    let nc = cost[c] + if dx != 0 && dy != 0 { 14 } else { 10 };
                    if nc < cost[n] {
                        cost[n] = nc;
                        from[n] = c;
                        open.push(Reverse((nc + heur(n), n)));
                    }
                }
            }
        }

        if from[goal] == usize::MAX {
            return None;
        }
        let mut path = Vec::new();
        let mut c = goal;
        while c != start {
            path.push((min_x + (c % w) as i32, min_y + (c / w) as i32));
            c = from[c];
        }
        path.push((sx0, sy0));
        path.reverse();
        Some(path)
    }

    fn coarse_fallback(&self, x0: i32, y0: i32, x1: i32, y1: i32, level: i32, step: i32) -> Vec<(i32, i32)> {
        let blocked = if level >= self.free_exp {
            &self.blocked_high
        } else {
            &self.blocked_low
        };
        let max_c = CELLS_PER_AXIS as i32 - 1;
        let sx = (x0 / CELL_SIZE).clamp(0, max_c);
        let sy = (y0 / CELL_SIZE).clamp(0, max_c);
        let tx = (x1 / CELL_SIZE).clamp(0, max_c);
        let ty = (y1 / CELL_SIZE).clamp(0, max_c);

        let straight_ok = || -> bool {
            let n = (tx - sx).abs().max((ty - sy).abs());
            let denom = n.max(1);
            for i in 0..=n {
                let cx = sx + (tx - sx) * i / denom;
                let cy = sy + (ty - sy) * i / denom;
                if blocked[(cy as usize) * CELLS_PER_AXIS + (cx as usize)] && !(cx == sx && cy == sy) {
                    return false;
                }
            }
            let dx = x1 - x0;
            let dy = y1 - y0;
            let d = dx.abs().max(dy.abs());
            let steps = ((d + step - 1) / step).max(1);
            for s in 1..steps {
                let nx = x0 + dx * s / steps;
                let ny = y0 + dy * s / steps;
                if self.forbidden(nx, ny, level) {
                    return false;
                }
            }
            !self.forbidden(x1, y1, level)
        };

        let mut cells = Vec::new();
        if straight_ok() {
            cells.push((x1, y1));
        } else {
            let total = CELLS_PER_AXIS * CELLS_PER_AXIS;
            let mut cost = vec![i32::MAX; total];
            let mut from = vec![usize::MAX; total];
            let mut open: BinaryHeap<Reverse<(i32, usize)>> = BinaryHeap::new();
            let heur = |c: usize| -> i32 {
                let dx = ((c % CELLS_PER_AXIS) as i32 - tx).abs();
                let dy = ((c / CELLS_PER_AXIS) as i32 - ty).abs();
                10 * dx.max(dy) + 4 * dx.min(dy)
            };
            let start = (sy as usize) * CELLS_PER_AXIS + (sx as usize);
            let goal = (ty as usize) * CELLS_PER_AXIS + (tx as usize);
            cost[start] = 0;
            open.push(Reverse((heur(start), start)));

            let mut expanded = 0usize;
            while let Some(Reverse((f, c))) = open.pop() {
                if expanded >= 600_000 {
                    break;
                }
                if c == goal {
                    break;
                }
                if f - heur(c) > cost[c] {
                    continue;
                }
                expanded += 1;
                let cx = (c % CELLS_PER_AXIS) as i32;
                let cy = (c / CELLS_PER_AXIS) as i32;
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = cx + dx;
                        let ny = cy + dy;
                        if nx < 0 || ny < 0 || nx > max_c || ny > max_c {
                            continue;
                        }
                        let n = (ny as usize) * CELLS_PER_AXIS + (nx as usize);
                        if blocked[n] && n != goal {
                            continue;
                        }
                        let nc = cost[c] + if dx != 0 && dy != 0 { 14 } else { 10 };
                        if nc < cost[n] {
                            cost[n] = nc;
                            from[n] = c;
                            open.push(Reverse((nc + heur(n), n)));
                        }
                    }
                }
            }
            if from[goal] == usize::MAX {
                return Vec::new();
            }
            let mut c = goal;
            while c != start {
                cells.push((
                    ((c % CELLS_PER_AXIS) as i32) * CELL_SIZE + CELL_SIZE / 2,
                    ((c / CELLS_PER_AXIS) as i32) * CELL_SIZE + CELL_SIZE / 2,
                ));
                c = from[c];
            }
            cells.reverse();
            if let Some(last) = cells.last_mut() {
                *last = (x1, y1);
            }
        }

        let mut out = Vec::new();
        let (mut px, mut py) = (x0, y0);
        for (cx, cy) in cells {
            let dx = cx - px;
            let dy = cy - py;
            let d = dx.abs().max(dy.abs());
            if d > step {
                let steps = (d + step - 1) / step;
                for s in 1..steps {
                    out.push((px + dx * s / steps, py + dy * s / steps));
                }
            }
            if cx != px || cy != py {
                px = cx;
                py = cy;
                out.push((px, py));
            }
        }
        out
    }
}

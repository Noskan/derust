//! Contiguous Struct-of-Arrays projectile arena (`ProjectileBatchSoA`) replacing
//! pointer-chasing `TreeNode` AoS arrow updates with cache-linear batch stepping.

use crate::projectile_soa::{ArrowStepInput, ArrowStepOutput, step_arrow};

/// Contiguous Struct-of-Arrays projectile arena for cache-linear batch stepping.
///
/// # Examples
///
/// ```
/// use tmclient_entities::projectile_soa::{ArrowStepInput, ProjectileBatchSoA};
///
/// let mut batch = ProjectileBatchSoA::with_capacity(4);
/// batch.push(&ArrowStepInput {
///     start_pos: [0.0, 0.0, 0.0],
///     target_pos: [10.0, 0.0, 0.0],
///     arc_height: 1.0,
///     start_time_ms: 0,
///     server_time_ms: 0,
///     lifetime_ms: 400,
///     proj_type: 151,
///     level: 1,
/// });
/// assert_eq!(batch.step_all(200), 1);
/// assert!((batch.outputs[0].current_pos[0] - 5.0).abs() < 1e-5);
/// assert_eq!(batch.step_all(500), 0);
/// assert_eq!(batch.outputs[0].arrived, 1);
/// ```
#[derive(Debug, Clone, Default)]
pub struct ProjectileBatchSoA {
    pub start_x: Vec<f32>,
    pub start_y: Vec<f32>,
    pub start_z: Vec<f32>,
    pub target_x: Vec<f32>,
    pub target_y: Vec<f32>,
    pub target_z: Vec<f32>,
    pub arc_heights: Vec<f32>,
    pub start_times_ms: Vec<u32>,
    pub lifetimes_ms: Vec<u32>,
    pub proj_types: Vec<i32>,
    pub levels: Vec<i32>,
    pub outputs: Vec<ArrowStepOutput>,
}

impl ProjectileBatchSoA {
    /// Pre-allocates parallel SoA vectors for `cap` projectiles.
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            start_x: Vec::with_capacity(cap),
            start_y: Vec::with_capacity(cap),
            start_z: Vec::with_capacity(cap),
            target_x: Vec::with_capacity(cap),
            target_y: Vec::with_capacity(cap),
            target_z: Vec::with_capacity(cap),
            arc_heights: Vec::with_capacity(cap),
            start_times_ms: Vec::with_capacity(cap),
            lifetimes_ms: Vec::with_capacity(cap),
            proj_types: Vec::with_capacity(cap),
            levels: Vec::with_capacity(cap),
            outputs: Vec::with_capacity(cap),
        }
    }

    /// Clears all parallel arrays while retaining allocated heap capacity.
    pub fn clear(&mut self) {
        self.start_x.clear();
        self.start_y.clear();
        self.start_z.clear();
        self.target_x.clear();
        self.target_y.clear();
        self.target_z.clear();
        self.arc_heights.clear();
        self.start_times_ms.clear();
        self.lifetimes_ms.clear();
        self.proj_types.clear();
        self.levels.clear();
        self.outputs.clear();
    }

    /// Returns the number of queued projectiles.
    #[inline]
    pub fn len(&self) -> usize {
        self.outputs.len()
    }

    /// Returns `true` if no projectiles are queued.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.outputs.is_empty()
    }

    /// Appends a projectile into the parallel SoA lanes.
    pub fn push(&mut self, inp: &ArrowStepInput) {
        self.start_x.push(inp.start_pos[0]);
        self.start_y.push(inp.start_pos[1]);
        self.start_z.push(inp.start_pos[2]);
        self.target_x.push(inp.target_pos[0]);
        self.target_y.push(inp.target_pos[1]);
        self.target_z.push(inp.target_pos[2]);
        self.arc_heights.push(inp.arc_height);
        self.start_times_ms.push(inp.start_time_ms);
        self.lifetimes_ms.push(inp.lifetime_ms);
        self.proj_types.push(inp.proj_type);
        self.levels.push(inp.level);
        self.outputs.push(ArrowStepOutput::default());
    }

    /// Steps all queued projectiles at `server_time_ms`, returning the active (non-arrived) count.
    pub fn step_all(&mut self, server_time_ms: u32) -> usize {
        let mut active = 0_usize;
        let starts = self.start_x.iter().zip(self.start_y.iter()).zip(self.start_z.iter());
        let targets = self.target_x.iter().zip(self.target_y.iter()).zip(self.target_z.iter());
        let meta = self
            .arc_heights
            .iter()
            .zip(self.start_times_ms.iter())
            .zip(self.lifetimes_ms.iter())
            .zip(self.proj_types.iter())
            .zip(self.levels.iter());

        for (((((&sx, &sy), &sz), ((&tx, &ty), &tz)), ((((&arc, &st), &lt), &pt), &lv)), out) in
            starts.zip(targets).zip(meta).zip(self.outputs.iter_mut())
        {
            *out = step_arrow(&ArrowStepInput {
                start_pos: [sx, sy, sz],
                target_pos: [tx, ty, tz],
                arc_height: arc,
                start_time_ms: st,
                server_time_ms,
                lifetime_ms: lt,
                proj_type: pt,
                level: lv,
            });
            if out.arrived == 0 {
                active += 1;
            }
        }
        active
    }
}

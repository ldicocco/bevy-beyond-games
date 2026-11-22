//! The clean room's model: a vertical section through one bay, with fan
//! filter units (FFUs) in the ceiling, a machine on the floor and return
//! grilles low in both side walls.
//!
//! The flow is potential flow, computed on a grid: the velocity is the
//! gradient of a potential that satisfies Laplace's equation, with the FFUs'
//! face velocity as inflow, the return grilles as outlets at one common
//! potential, and no flow through walls, ceiling, floor and machine. It is
//! inviscid: no turbulence, no wake behind the machine. It does conserve mass,
//! and the split between the returns comes out of the solution.

use std::time::Instant;

use bevy::math::{Rect, Vec2};
use bevy::prelude::Resource;

use crate::field::rk4_step;

/// Seconds per hour, for flows in m^3/h.
const S_PER_H: f32 = 3600.0;

// ANCHOR: layout
/// One fan filter unit in the ceiling.
#[derive(Clone, Copy, Debug)]
pub struct Ffu {
    /// Left and right edge of its face, m from the left wall.
    pub x: (f32, f32),
    /// Face velocity when running, m/s (0.45 is typical).
    pub face_velocity: f32,
    /// Whether it runs.
    pub on: bool,
}

/// The room, as built: dimensions, the FFUs, the machine and the returns.
#[derive(Clone, Debug)]
pub struct RoomLayout {
    /// Width and height of the section, m.
    pub size: Vec2,
    /// Depth of the section, m: one row of FFUs, for flows in m^3/h.
    pub depth: f32,
    /// Grid cell size, m.
    pub cell: f32,
    pub ffus: Vec<Ffu>,
    /// The machine, standing on the floor.
    pub machine: Rect,
    /// Bottom and top edge of the return grilles in both walls, m.
    pub returns: (f32, f32),
}

impl Default for RoomLayout {
    fn default() -> Self {
        let ffu = |x0: f32| Ffu {
            x: (x0, x0 + 1.2),
            face_velocity: 0.45,
            on: true,
        };
        Self {
            size: Vec2::new(6.0, 3.0),
            depth: 0.6,
            cell: 0.05,
            ffus: vec![ffu(0.3), ffu(1.7), ffu(3.1), ffu(4.5)],
            machine: Rect::new(3.2, 0.0, 4.6, 1.1),
            returns: (0.05, 0.65),
        }
    }
}
// ANCHOR_END: layout

/// The grid the potential lives on: `nx` by `ny` cells of `cell` meters.
#[derive(Clone, Copy, Debug)]
pub struct Grid {
    /// Cells across, from the left wall.
    pub nx: usize,
    /// Cells up, from the floor.
    pub ny: usize,
    /// Cell size, m.
    pub cell: f32,
}

impl Grid {
    fn index(&self, i: usize, j: usize) -> usize {
        j * self.nx + i
    }

    /// Center of cell (i, j), m.
    pub fn center(&self, i: usize, j: usize) -> Vec2 {
        Vec2::new((i as f32 + 0.5) * self.cell, (j as f32 + 0.5) * self.cell)
    }
}

/// How a solve went.
#[derive(Clone, Copy, Debug, Default)]
pub struct SolveStats {
    /// Sweeps over the grid until the change fell below the tolerance.
    pub iterations: u32,
    /// The largest change of the potential in the last iteration, m^2/s.
    pub last_change: f32,
    /// Wall-clock time of the solve, ms.
    pub millis: f32,
}

/// Flows through the boundary, m^3/h.
#[derive(Clone, Debug, Default)]
pub struct Flows {
    /// What each FFU supplies.
    pub ffus: Vec<f32>,
    /// What leaves through the return grille in the left wall.
    pub left_return: f32,
    /// What leaves through the return grille in the right wall.
    pub right_return: f32,
}

impl Flows {
    /// The FFUs' flows together.
    pub fn supply(&self) -> f32 {
        self.ffus.iter().sum()
    }

    /// The returns' flows together.
    pub fn exhaust(&self) -> f32 {
        self.left_return + self.right_return
    }
}

/// Where the air from one FFU goes, from pathlines traced in the model:
/// times from the FFU's face to a return grille.
#[derive(Clone, Copy, Debug, Default)]
pub struct Transit {
    /// Statistics of the times of the pathlines that reach a return, s.
    pub min_s: f32,
    pub mean_s: f32,
    pub median_s: f32,
    pub max_s: f32,
    /// Fraction of the pathlines that leave through the left return.
    pub left_share: f32,
    /// Pathlines that ran into the machine's top (the stagnation point
    /// there): the particles' kill box removes them.
    pub on_machine: usize,
    /// Pathlines still in the room after the time limit.
    pub stalled: usize,
    /// Pathlines traced.
    pub seeds: usize,
}

impl Transit {
    /// Mean time a particle of this FFU spends in the view, if it lives
    /// `lifetime` seconds at most.
    pub fn mean_residence(&self, lifetime: f32) -> f32 {
        let left = self.seeds - self.on_machine - self.stalled;
        let exits = self.mean_s.min(lifetime) * left as f32;
        (exits + lifetime * self.stalled as f32) / self.seeds as f32
    }
}

// Face types of a cell, precomputed once per layout.
#[derive(Clone, Copy)]
enum Face {
    /// Another fluid cell, by index.
    Fluid(usize),
    /// Wall, ceiling, floor or machine: no flow.
    Wall,
    /// An FFU's face: air enters at this speed.
    Inflow(f32),
    /// A return grille: the potential is zero on the face.
    Outlet,
}

// ANCHOR: model
/// The model: the layout, the potential and the velocities it gives.
#[derive(Resource, Clone)]
pub struct RoomModel {
    layout: RoomLayout,
    grid: Grid,
    solid: Vec<bool>,
    // f64: the potential's differences are small next to its values.
    phi: Vec<f64>,
    velocity: Vec<Vec2>,
    flows: Flows,
    stats: SolveStats,
}
// ANCHOR_END: model

impl RoomModel {
    /// A model of `layout`, solved.
    pub fn new(layout: RoomLayout) -> Self {
        let grid = Grid {
            nx: (layout.size.x / layout.cell).round() as usize,
            ny: (layout.size.y / layout.cell).round() as usize,
            cell: layout.cell,
        };
        let solid = (0..grid.ny)
            .flat_map(|j| (0..grid.nx).map(move |i| (i, j)))
            .map(|(i, j)| layout.machine.contains(grid.center(i, j)))
            .collect();
        let mut model = Self {
            phi: vec![0.0; grid.nx * grid.ny],
            velocity: vec![Vec2::ZERO; grid.nx * grid.ny],
            layout,
            grid,
            solid,
            flows: Flows::default(),
            stats: SolveStats::default(),
        };
        model.solve();
        model
    }

    pub fn layout(&self) -> &RoomLayout {
        &self.layout
    }

    pub fn grid(&self) -> Grid {
        self.grid
    }

    pub fn size(&self) -> Vec2 {
        self.layout.size
    }

    pub fn machine(&self) -> Rect {
        self.layout.machine
    }

    pub fn flows(&self) -> &Flows {
        &self.flows
    }

    pub fn stats(&self) -> SolveStats {
        self.stats
    }

    /// Velocity at the center of cell (i, j), m/s.
    pub fn cell_velocity(&self, i: usize, j: usize) -> Vec2 {
        self.velocity[self.grid.index(i, j)]
    }

    /// Volume of the room, m^3.
    pub fn volume(&self) -> f32 {
        let m = self.layout.machine;
        (self.layout.size.x * self.layout.size.y - m.width() * m.height())
            * self.layout.depth
    }

    /// Air changes per hour: supply over volume.
    pub fn air_changes_per_hour(&self) -> f32 {
        self.flows.supply() / self.volume()
    }

    /// Top of the color map: twice the highest FFU face velocity.
    pub fn color_scale_max(&self) -> f32 {
        2.0 * self
            .layout
            .ffus
            .iter()
            .map(|f| f.face_velocity)
            .fold(0.0, f32::max)
    }

    /// Switch an FFU on or off, and solve again.
    pub fn set_ffu(&mut self, index: usize, on: bool) {
        if self.layout.ffus[index].on != on {
            self.layout.ffus[index].on = on;
            self.solve();
        }
    }

    /// Set every FFU's face velocity, and solve again. The potential is
    /// linear in the inflow, so scaling it first leaves the solver almost
    /// nothing to do.
    pub fn set_face_velocity(&mut self, face_velocity: f32) {
        let old = self.layout.ffus[0].face_velocity;
        for ffu in &mut self.layout.ffus {
            ffu.face_velocity = face_velocity;
        }
        if old > 0.0 {
            let ratio = f64::from(face_velocity / old);
            self.phi.iter_mut().for_each(|phi| *phi *= ratio);
        }
        self.solve();
    }

    /// The air an FFU supplies, m^2/s per meter of depth: what crosses the
    /// section's ceiling, and what the particle spawn rate follows.
    pub fn ffu_section_flow(&self, index: usize) -> f32 {
        self.flows.ffus[index] / (S_PER_H * self.layout.depth)
    }

    // The four faces of cell (i, j): left, right, bottom, top.
    fn faces(&self, i: usize, j: usize) -> [Face; 4] {
        let g = self.grid;
        let c = g.center(i, j);
        let (r0, r1) = self.layout.returns;
        let wall_or_outlet = if (r0..r1).contains(&c.y) {
            Face::Outlet
        } else {
            Face::Wall
        };
        let neighbor = |ii: usize, jj: usize| {
            let k = g.index(ii, jj);
            if self.solid[k] {
                Face::Wall
            } else {
                Face::Fluid(k)
            }
        };
        let left = if i == 0 {
            wall_or_outlet
        } else {
            neighbor(i - 1, j)
        };
        let right = if i == g.nx - 1 {
            wall_or_outlet
        } else {
            neighbor(i + 1, j)
        };
        let bottom = if j == 0 {
            Face::Wall
        } else {
            neighbor(i, j - 1)
        };
        let top = if j == g.ny - 1 {
            self.layout
                .ffus
                .iter()
                .find(|f| f.on && (f.x.0..f.x.1).contains(&c.x))
                .map_or(Face::Wall, |f| Face::Inflow(f.face_velocity))
        } else {
            neighbor(i, j + 1)
        };
        [left, right, bottom, top]
    }

    // ANCHOR: solve
    /// Solve Laplace's equation for the potential by successive
    /// over-relaxation, starting from the current potential (a warm start
    /// after a small change), then derive velocities and flows.
    ///
    /// For each fluid cell, the outward flows through its four faces sum to
    /// zero: (phi_n - phi) / h to a fluid neighbor, nothing through a wall,
    /// -v through an FFU's face, and -2 phi / h through a return grille,
    /// where the potential is zero on the face.
    pub fn solve(&mut self) {
        let start = Instant::now();
        let g = self.grid;
        let h = g.cell;
        // Per fluid cell: its fluid neighbors, the denominator and the source.
        let mut cells = Vec::new();
        for j in 0..g.ny {
            for i in 0..g.nx {
                let k = g.index(i, j);
                if self.solid[k] {
                    continue;
                }
                let (mut neighbors, mut weight, mut source) = (Vec::new(), 0.0, 0.0f64);
                for face in self.faces(i, j) {
                    match face {
                        Face::Fluid(n) => {
                            neighbors.push(n);
                            weight += 1.0;
                        }
                        Face::Wall => {}
                        Face::Inflow(v) => source -= f64::from(v * h),
                        Face::Outlet => weight += 2.0,
                    }
                }
                cells.push((k, neighbors, weight, source));
            }
        }
        let omega = 1.95;
        let tolerance = 1e-7;
        let mut iterations = 0;
        let mut last_change = f64::MAX;
        while last_change > tolerance && iterations < 20_000 {
            last_change = 0.0;
            for (k, neighbors, weight, source) in &cells {
                let sum: f64 = neighbors.iter().map(|&n| self.phi[n]).sum();
                let target = (sum + source) / weight;
                let change = omega * (target - self.phi[*k]);
                self.phi[*k] += change;
                last_change = last_change.max(change.abs());
            }
            iterations += 1;
        }
        self.derive_velocities();
        self.stats = SolveStats {
            iterations,
            last_change: last_change as f32,
            millis: start.elapsed().as_secs_f32() * 1000.0,
        };
    }
    // ANCHOR_END: solve

    // Velocities on the faces from the potential's differences, then at the
    // cell centers as the mean of opposite faces; flows through the boundary.
    fn derive_velocities(&mut self) {
        let g = self.grid;
        let h = g.cell;
        let depth = self.layout.depth;
        let mut flows = Flows {
            ffus: vec![0.0; self.layout.ffus.len()],
            ..Flows::default()
        };
        for j in 0..g.ny {
            for i in 0..g.nx {
                let k = g.index(i, j);
                if self.solid[k] {
                    self.velocity[k] = Vec2::ZERO;
                    continue;
                }
                let phi = self.phi[k];
                // Outward velocity through each face.
                let out = self.faces(i, j).map(|face| match face {
                    Face::Fluid(n) => ((self.phi[n] - phi) / f64::from(h)) as f32,
                    Face::Wall => 0.0,
                    Face::Inflow(v) => -v,
                    Face::Outlet => (-2.0 * phi / f64::from(h)) as f32,
                });
                let [left, right, bottom, top] = out;
                self.velocity[k] =
                    Vec2::new((right - left) / 2.0, (top - bottom) / 2.0);
                // Boundary flows, m^3/h.
                let to_m3h = h * depth * S_PER_H;
                if i == 0 {
                    flows.left_return += left * to_m3h;
                }
                if i == g.nx - 1 {
                    flows.right_return += right * to_m3h;
                }
                if j == g.ny - 1 && top < 0.0 {
                    let c = g.center(i, j);
                    if let Some(n) = self
                        .layout
                        .ffus
                        .iter()
                        .position(|f| (f.x.0..f.x.1).contains(&c.x))
                    {
                        flows.ffus[n] -= top * to_m3h;
                    }
                }
            }
        }
        self.flows = flows;
    }

    // ANCHOR: velocity_at
    /// Velocity at `p`, m/s, bilinearly interpolated between cell centers,
    /// clamped at the edges: the same scheme as the particles' expression.
    pub fn velocity_at(&self, p: Vec2) -> Vec2 {
        let g = self.grid;
        let q = p / g.cell - 0.5;
        let last = Vec2::new(g.nx as f32 - 2.0, g.ny as f32 - 2.0);
        let i0 = q.floor().clamp(Vec2::ZERO, last);
        let f = (q - i0).clamp(Vec2::ZERO, Vec2::ONE);
        let (i, j) = (i0.x as usize, i0.y as usize);
        let v = |di: usize, dj: usize| self.cell_velocity(i + di, j + dj);
        let bottom = v(0, 0).lerp(v(1, 0), f.x);
        let top = v(0, 1).lerp(v(1, 1), f.x);
        bottom.lerp(top, f.y)
    }
    // ANCHOR_END: velocity_at

    // ANCHOR: transit
    /// Trace `seeds` pathlines from just below the face of FFU `index`, with
    /// RK4 in 10 ms steps, until they leave the room or `limit` seconds pass.
    pub fn transit(&self, index: usize, seeds: usize, limit: f32) -> Transit {
        let ffu = self.layout.ffus[index];
        let y0 = self.layout.size.y - 0.5 * self.grid.cell;
        let dt = 0.01;
        let mut times = Vec::new();
        let (mut left, mut on_machine, mut stalled) = (0, 0, 0);
        for s in 0..seeds {
            let x0 = ffu.x.0 + (s as f32 + 0.5) / seeds as f32 * (ffu.x.1 - ffu.x.0);
            let mut p = Vec2::new(x0, y0);
            let mut t = 0.0;
            loop {
                if p.x < 0.0 || p.x > self.layout.size.x {
                    times.push(t);
                    if p.x < 0.0 {
                        left += 1;
                    }
                    break;
                }
                if self.layout.machine.contains(p) {
                    on_machine += 1;
                    break;
                }
                if t > limit {
                    stalled += 1;
                    break;
                }
                p = rk4_step(|q| self.velocity_at(q), p, dt);
                t += dt;
            }
        }
        times.sort_by(f32::total_cmp);
        let exits = times.len().max(1) as f32;
        Transit {
            min_s: times.first().copied().unwrap_or(f32::NAN),
            mean_s: times.iter().sum::<f32>() / exits,
            median_s: times.get(times.len() / 2).copied().unwrap_or(f32::NAN),
            max_s: times.last().copied().unwrap_or(f32::NAN),
            left_share: left as f32 / exits,
            on_machine,
            stalled,
            seeds,
        }
    }
    // ANCHOR_END: transit
}

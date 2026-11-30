//! The cylinder flow: the formula is potential flow, and the expression the
//! GPU gets computes the same numbers as the CPU.

use bevy::math::{Vec2, Vec3};
use bevy_hanabi::{
    Attribute, BinaryOperator, Expr, ExprHandle, ExprWriter, Module, ScalarValue,
    UnaryOperator, Value,
};
use ch12_flow_particles::cylinder::CylinderFlow;
use ch12_flow_particles::field::{
    Cpu, cylinder_velocity, cylinder_velocity_cpu, midpoint_velocity, rk4_step,
};

// ANCHOR: interpreter
/// A value of the expressions the cylinder formula uses.
#[derive(Clone, Copy, Debug)]
enum V {
    S(f32),
    V3(Vec3),
}

/// Evaluate an expression of Hanabi's tree on the CPU, for one particle at
/// `position` and the property `free_stream`. Only the operations the
/// formula uses are interpreted; anything else panics.
fn eval(module: &Module, handle: ExprHandle, position: Vec3, free_stream: f32) -> V {
    let scalar = |h| match eval(module, h, position, free_stream) {
        V::S(x) => x,
        other @ V::V3(_) => panic!("expected a scalar, got {other:?}"),
    };
    match module.get(handle).expect("handle of this module") {
        Expr::Literal(literal) => match literal.value {
            Value::Scalar(ScalarValue::Float(x)) => V::S(x),
            other => panic!("literal {other:?}"),
        },
        Expr::Attribute(a) if a.attr == Attribute::POSITION => V::V3(position),
        Expr::Property(p) => {
            let name = module.get_property(p.property).unwrap().name();
            assert_eq!(name, "free_stream");
            V::S(free_stream)
        }
        Expr::Unary { op, expr } => {
            match (op, eval(module, *expr, position, free_stream)) {
                (UnaryOperator::X, V::V3(v)) => V::S(v.x),
                (UnaryOperator::Y, V::V3(v)) => V::S(v.y),
                (op, v) => panic!("unary {op:?} on {v:?}"),
            }
        }
        Expr::Binary { op, left, right } => {
            let (a, b) = (scalar(*left), scalar(*right));
            V::S(match op {
                BinaryOperator::Add => a + b,
                BinaryOperator::Sub => a - b,
                BinaryOperator::Mul => a * b,
                BinaryOperator::Div => a / b,
                other => panic!("binary {other:?}"),
            })
        }
        other => panic!("not interpreted: {other:?}"),
    }
}

#[test]
fn the_gpu_expression_computes_the_cpu_formula() {
    let flow = CylinderFlow::default();
    let w = ExprWriter::new();
    let free_stream = w.add_property("free_stream", 1.0.into());
    let p = w.attr(Attribute::POSITION);
    let (u, v) =
        cylinder_velocity(&w, p.clone().x(), p.y(), w.prop(free_stream), flow.radius);
    let (u, v) = (u.expr(), v.expr());
    let module = w.finish();

    let mut checked = 0;
    for i in -12..=12 {
        for j in -12..=12 {
            let at = Vec2::new(i as f32, j as f32) * 0.1;
            if at.length() < flow.radius {
                continue;
            }
            let free_stream = 0.7;
            let cpu = cylinder_velocity_cpu(at, free_stream, flow.radius);
            let gpu = Vec2::new(
                match eval(&module, u, at.extend(0.0), free_stream) {
                    V::S(x) => x,
                    V::V3(_) => unreachable!(),
                },
                match eval(&module, v, at.extend(0.0), free_stream) {
                    V::S(x) => x,
                    V::V3(_) => unreachable!(),
                },
            );
            assert!((gpu - cpu).length() < 1e-6, "at {at}: {gpu} vs {cpu}");
            checked += 1;
        }
    }
    assert_eq!(checked, 616);
}
// ANCHOR_END: interpreter

// ANCHOR: potential_flow
#[test]
fn the_formula_is_potential_flow_past_the_pipe() {
    let flow = CylinderFlow::default();
    let (r, u) = (flow.radius, flow.free_stream);
    for k in 0..36 {
        let angle = k as f32 * std::f32::consts::TAU / 36.0;
        let normal = Vec2::from_angle(angle);
        let on_surface = flow.velocity(r * normal);
        // No flow through the pipe's wall...
        assert!(on_surface.dot(normal).abs() < 1e-5);
        // ...and the textbook surface speed, 2 U |sin(angle)|.
        let expected = 2.0 * u * angle.sin().abs();
        assert!((on_surface.length() - expected).abs() < 1e-5);
    }
    // Far away, the free stream.
    assert!((flow.velocity(Vec2::new(-100.0, 30.0)) - Vec2::X * u).length() < 1e-4);
    // Incompressible: the divergence vanishes (central differences).
    let h = 1e-3;
    for at in [
        Vec2::new(0.3, 0.1),
        Vec2::new(-0.25, -0.2),
        Vec2::new(0.0, 0.5),
    ] {
        let du_dx = (flow.velocity(at + Vec2::X * h).x
            - flow.velocity(at - Vec2::X * h).x)
            / (2.0 * h);
        let dv_dy = (flow.velocity(at + Vec2::Y * h).y
            - flow.velocity(at - Vec2::Y * h).y)
            / (2.0 * h);
        assert!((du_dx + dv_dy).abs() < 1e-2, "divergence at {at}");
    }
}
// ANCHOR_END: potential_flow

// ANCHOR: euler_test
/// Where a particle released `y0` above the axis leaves the panel, moved in
/// steps of 1/60 s as the GPU moves it: by `velocity(p) * dt`.
fn exit_height(flow: &CylinderFlow, y0: f32, midpoint: bool) -> f32 {
    let dt = 1.0 / 60.0;
    let mut p = Vec2::new(-flow.half_width, y0);
    while p.x < flow.half_width {
        let (u, v) = if midpoint {
            let field =
                |x, y| cylinder_velocity(&Cpu, x, y, flow.free_stream, flow.radius);
            midpoint_velocity(&Cpu, p.x, p.y, dt, field)
        } else {
            cylinder_velocity(&Cpu, p.x, p.y, flow.free_stream, flow.radius)
        };
        p += dt * Vec2::new(u, v);
    }
    p.y
}

#[test]
fn euler_steps_drift_off_the_streamline_and_midpoint_steps_do_not() {
    let flow = CylinderFlow::default();
    // In potential flow past a cylinder, a streamline leaves at the height
    // it came in at (the flow is symmetric front to back).
    for (y0, euler_at_least) in [(0.01, 0.04), (0.05, 0.069), (0.2, 0.204)] {
        let euler = exit_height(&flow, y0, false);
        let midpoint = exit_height(&flow, y0, true);
        assert!(euler > euler_at_least, "Euler from {y0}: {euler}");
        assert!(
            (midpoint - y0).abs() < 0.0002,
            "midpoint from {y0}: {midpoint}"
        );
    }
}
// ANCHOR_END: euler_test

#[test]
fn particles_near_the_axis_need_longer_than_any_lifetime() {
    let flow = CylinderFlow::default();
    let times: Vec<f32> = [0.5, 0.1, 0.01, 0.001]
        .iter()
        .map(|&y0| flow.transit_time(y0, 100.0).unwrap())
        .collect();
    // The closer to the dividing streamline, the longer the way around.
    assert!(times.windows(2).all(|t| t[0] < t[1]), "{times:?}");
    // On the axis, the particle never gets around: it stalls at the front.
    assert_eq!(flow.transit_time(0.0, 100.0), None);
    // Time scales with 1 / U: twice the speed, half the lifetime.
    let fast = CylinderFlow {
        free_stream: 2.0,
        ..flow
    };
    assert!((fast.lifetime(0.01) - flow.lifetime(0.01) / 2.0).abs() < 0.01);
}

#[test]
fn rk4_keeps_a_particle_on_its_circle_where_euler_spirals_out() {
    // A rigid rotation, once around in 1,000 steps: every pathline is a
    // circle about the origin.
    let rotation = |p: Vec2| p.perp();
    let steps = 1000;
    let dt = std::f32::consts::TAU / steps as f32;
    let start = Vec2::new(1.0, 0.0);
    let (mut rk4, mut euler) = (start, start);
    for _ in 0..steps {
        rk4 = rk4_step(rotation, rk4, dt);
        euler += dt * rotation(euler);
    }
    assert!((rk4 - start).length() < 1e-4, "RK4 ends at {rk4}");
    // Each Euler step grows the radius by sqrt(1 + dt^2): 2 % in a turn.
    assert!(
        (euler.length() - 1.02).abs() < 0.001,
        "Euler ends at {euler}"
    );
}

#[test]
fn the_spawn_rate_keeps_the_seeding_density() {
    // Far from the pipe, the air crosses the panel at U in 2 h / U seconds;
    // what the inlet releases in that time fills the panel's (2 h)^2.
    for free_stream in [0.2, 1.0, 2.0] {
        let flow = CylinderFlow {
            free_stream,
            ..CylinderFlow::default()
        };
        let side = 2.0 * flow.half_width;
        let in_panel = flow.spawn_rate() * side / flow.free_stream;
        let wanted = flow.particles_per_m2 * side * side;
        assert!((in_panel - wanted).abs() < 1e-6 * wanted, "{in_panel}");
    }
}

// harness: headless
//! Warehouse stock management with resources, commands and change detection.
//!
//! A small warehouse feeds a stamping press on a production line. Every
//! update is one simulated hour: the press consumes material in batches,
//! purchase orders are placed when stock falls below a reorder point, and
//! suppliers deliver after a lead time (delayed commands). Reports print only
//! when something actually changed.
//!
//! Demonstrates: resources (`insert_resource`, `init_resource`, `FromWorld`,
//! `Option<Res<T>>`, observers on a resource), `Commands`, `spawn_batch`,
//! custom and delayed commands, an exclusive system with `despawn_all`,
//! `Added`/`Changed`/`Ref`/`RemovedComponents`, `set_if_neq` and `Local<T>`.
//!
//! Run with: `cargo run --example ch05_warehouse`

use std::time::Duration;

use bevy::{prelude::*, time::TimeUpdateStrategy};

/// One simulated hour lasts 100 ms on Bevy's virtual clock. Every update
/// advances the clock by exactly this much (see `main`), so one update is one
/// hour. Chapter 9 explains clocks in depth.
const HOUR: Duration = Duration::from_millis(100);
/// The press runs one batch every this many hours.
const BATCH_EVERY_HOURS: u64 = 4;
/// A shift lasts this many hours; the shift report runs at its end.
const SHIFT_HOURS: u64 = 16;
/// Stop after two shifts.
const SIMULATED_HOURS: u64 = 32;

/// Current simulated hour, derived from Bevy's clock.
fn hour_of(time: &Time) -> u64 {
    (time.elapsed().as_millis() / HOUR.as_millis()) as u64
}

/// The materials, usable as array indices (`material as usize`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Material {
    Steel,
    Bolts,
    Paint,
}

const MATERIALS: [Material; 3] = [Material::Steel, Material::Bolts, Material::Paint];

/// Per-material planning data.
struct MaterialSpec {
    initial_stock: u32,
    usage_per_batch: u32,
    lead_time_hours: u32,
    order_quantity: u32,
}

// ANCHOR: resources
/// Static plant parameters, indexed by `Material`. Inserted by `main`.
#[derive(Resource)]
struct PlantConfig {
    materials: [MaterialSpec; 3],
}

/// Reorder points per material, derived from the plant configuration.
#[derive(Resource)]
struct ReorderPolicy {
    reorder_point: [u32; 3],
}

impl FromWorld for ReorderPolicy {
    /// Called by `init_resource`: it can read anything already in the World.
    fn from_world(world: &mut World) -> Self {
        let config = world.resource::<PlantConfig>();
        let reorder_point = config.materials.each_ref().map(|spec| {
            // Enough stock to keep producing while an order is on its way,
            // plus one batch of safety stock.
            let lead_time = u64::from(spec.lead_time_hours);
            let batches_during_lead_time = lead_time.div_ceil(BATCH_EVERY_HOURS) as u32;
            spec.usage_per_batch * (batches_during_lead_time + 1)
        });
        Self { reorder_point }
    }
}

/// Production counters. `Default` gives us `init_resource` for free.
#[derive(Resource, Default)]
struct ProductionStats {
    batches: u32,
    starved: u32,
}

/// Exists only while the press is down for maintenance.
#[derive(Resource)]
struct Maintenance;
// ANCHOR_END: resources

// ANCHOR: components
/// A storage bin that holds one material.
#[derive(Component)]
struct Bin {
    material: Material,
}

/// Units currently in a bin.
#[derive(Component, PartialEq)]
struct StockLevel(u32);

/// An open purchase order. Lives as its own entity.
#[derive(Component, Clone)]
struct PurchaseOrder {
    number: u32,
    material: Material,
    quantity: u32,
}

/// Marks a purchase order whose goods have arrived.
#[derive(Component)]
struct Delivered;
// ANCHOR_END: components

// ANCHOR: low_stock_resources
/// Materials currently below their reorder point, updated with `set_if_neq`.
#[derive(Resource, Default, PartialEq)]
struct LowStock(Vec<Material>);

/// The same data, but assigned naively every hour (the pitfall).
#[derive(Resource, Default)]
struct NaiveLowStock(Vec<Material>);

/// How often each "dashboard panel" decided it had to refresh.
#[derive(Resource, Default)]
struct PanelRefreshes {
    naive: u32,
    set_if_neq: u32,
    local_compare: u32,
}
// ANCHOR_END: low_stock_resources

// ANCHOR: main
fn main() {
    App::new()
        .add_plugins(MinimalPlugins)
        // Advance the clock by exactly one simulated hour per update.
        .insert_resource(TimeUpdateStrategy::ManualDuration(HOUR))
        .insert_resource(PlantConfig {
            // initial stock, usage per batch, lead time (h), order size
            materials: [
                spec(30, 40, 6, 160),   // steel
                spec(900, 150, 3, 600), // bolts
                spec(60, 10, 14, 30),   // paint
            ],
        })
        // Order matters: `ReorderPolicy::from_world` reads `PlantConfig`.
        .init_resource::<ReorderPolicy>()
        .init_resource::<ProductionStats>()
        .init_resource::<LowStock>()
        .init_resource::<NaiveLowStock>()
        .init_resource::<PanelRefreshes>()
        // ANCHOR: resource_observers
        // Resources are entities since Bevy 0.19, so their lifecycle can be
        // observed like any component's (observers: Chapter 7).
        .add_observer(|_: On<Add<Maintenance>>, time: Res<Time>| {
            println!("[h{:02}] maintenance starts, press locked", hour_of(&time));
        })
        .add_observer(|_: On<Remove<Maintenance>>, time: Res<Time>| {
            println!("[h{:02}] maintenance done, press released", hour_of(&time));
        })
        // ANCHOR_END: resource_observers
        .add_systems(Startup, (setup_bins, plan_maintenance))
        .add_systems(
            Update,
            (
                run_press,
                place_orders,
                log_orders,
                report_stock,
                flag_low_stock,
                (naive_panel, set_if_neq_panel, local_compare_panel),
            )
                .chain(),
        )
        .add_systems(PostUpdate, close_shift)
        .add_systems(Last, (log_archived_orders, stop_after_two_shifts).chain())
        .run();
}

fn spec(initial: u32, usage: u32, lead: u32, qty: u32) -> MaterialSpec {
    MaterialSpec {
        initial_stock: initial,
        usage_per_batch: usage,
        lead_time_hours: lead,
        order_quantity: qty,
    }
}
// ANCHOR_END: main

// ANCHOR: setup_bins
/// Spawns one bin per material in a single batch.
fn setup_bins(
    mut commands: Commands,
    config: Res<PlantConfig>,
    policy: Res<ReorderPolicy>,
) {
    let bins = MATERIALS.map(|material| {
        let initial = config.materials[material as usize].initial_stock;
        (Bin { material }, StockLevel(initial))
    });
    commands.spawn_batch(bins);
    let [steel, bolts, paint] = policy.reorder_point;
    println!("reorder points: steel {steel}, bolts {bolts}, paint {paint}");
}
// ANCHOR_END: setup_bins

// ANCHOR: plan_maintenance
/// Schedules a maintenance window from hour 20 to hour 28.
fn plan_maintenance(mut commands: Commands) {
    let mut delayed = commands.delayed();
    delayed.duration(HOUR * 20).insert_resource(Maintenance);
    delayed.duration(HOUR * 28).remove_resource::<Maintenance>();
}
// ANCHOR_END: plan_maintenance

// ANCHOR: run_press
/// Runs one batch every `BATCH_EVERY_HOURS`, if material and press allow.
fn run_press(
    time: Res<Time>,
    config: Res<PlantConfig>,
    maintenance: Option<Res<Maintenance>>,
    mut stats: ResMut<ProductionStats>,
    mut bins: Query<(&Bin, &mut StockLevel)>,
) {
    let hour = hour_of(&time);
    if hour == 0 || !hour.is_multiple_of(BATCH_EVERY_HOURS) || maintenance.is_some() {
        return;
    }
    // Check first, then mutate: reading through `&mut StockLevel` with
    // `iter()` does not mark anything as changed.
    let usage = |bin: &Bin| config.materials[bin.material as usize].usage_per_batch;
    let enough = bins.iter().all(|(bin, level)| level.0 >= usage(bin));
    if !enough {
        stats.starved += 1;
        println!("[h{hour:02}] press starved: not enough material");
        return;
    }
    for (bin, mut level) in &mut bins {
        level.0 -= usage(bin);
    }
    stats.batches += 1;
}
// ANCHOR_END: run_press

// ANCHOR: place_orders
/// Places a purchase order when a bin drops below its reorder point.
fn place_orders(
    mut commands: Commands,
    mut next_order_number: Local<u32>,
    config: Res<PlantConfig>,
    policy: Res<ReorderPolicy>,
    changed_bins: Query<(&Bin, &StockLevel), Changed<StockLevel>>,
    open_orders: Query<&PurchaseOrder, Without<Delivered>>,
) {
    for (bin, level) in &changed_bins {
        let material = bin.material;
        let already_ordered =
            open_orders.iter().any(|order| order.material == material);
        if level.0 >= policy.reorder_point[material as usize] || already_ordered {
            continue;
        }
        *next_order_number += 1;
        let spec = &config.materials[material as usize];
        // The entity id is reserved immediately; the components arrive at
        // the next sync point.
        let order = commands
            .spawn(PurchaseOrder {
                number: *next_order_number,
                material,
                quantity: spec.order_quantity,
            })
            .id();
        // Goods arrive after the supplier's lead time.
        commands
            .delayed()
            .duration(HOUR * spec.lead_time_hours)
            .queue(ReceiveDelivery { order });
    }
}
// ANCHOR_END: place_orders

// ANCHOR: receive_delivery
/// A custom command: books a delivery into its bin and marks the order.
struct ReceiveDelivery {
    order: Entity,
}

impl Command for ReceiveDelivery {
    type Out = Result;

    fn apply(self, world: &mut World) -> Result {
        let order = world
            .get::<PurchaseOrder>(self.order)
            .ok_or("purchase order no longer exists")?
            .clone();
        let mut bins = world.query::<(&Bin, &mut StockLevel)>();
        for (bin, mut level) in bins.iter_mut(world) {
            if bin.material == order.material {
                level.0 += order.quantity;
            }
        }
        world.entity_mut(self.order).insert(Delivered);
        Ok(())
    }
}
// ANCHOR_END: receive_delivery

// ANCHOR: logging
/// `Added<T>` matches entities whose `T` was added since this system last ran.
fn log_orders(
    time: Res<Time>,
    placed: Query<&PurchaseOrder, Added<PurchaseOrder>>,
    delivered: Query<&PurchaseOrder, Added<Delivered>>,
) {
    let placed = placed.iter().map(|order| ("placed", order));
    let delivered = delivered.iter().map(|order| ("delivered", order));
    for (what, order) in placed.chain(delivered) {
        println!(
            "[h{:02}] order #{} {what}: {} x {:?}",
            hour_of(&time),
            order.number,
            order.quantity,
            order.material
        );
    }
}

/// Prints all stock levels, but only in hours where at least one changed.
/// `Ref<T>` gives read-only access plus change-detection information.
fn report_stock(time: Res<Time>, bins: Query<(&Bin, Ref<StockLevel>)>) {
    if !bins.iter().any(|(_, level)| level.is_changed()) {
        return;
    }
    let mut line = format!("[h{:02}] stock", hour_of(&time));
    for (bin, level) in &bins {
        let mark = if level.is_changed() { "*" } else { " " };
        line += &format!("  {:?} {:>4}{mark}", bin.material, level.0);
    }
    println!("{line}");
}
// ANCHOR_END: logging

// ANCHOR: flag_low_stock
/// Recomputes the low-stock list every hour, and stores it twice.
fn flag_low_stock(
    policy: Res<ReorderPolicy>,
    bins: Query<(&Bin, &StockLevel)>,
    mut low: ResMut<LowStock>,
    mut naive: ResMut<NaiveLowStock>,
) {
    let mut below: Vec<Material> = bins
        .iter()
        .filter(|(bin, level)| level.0 < policy.reorder_point[bin.material as usize])
        .map(|(bin, _)| bin.material)
        .collect();
    below.sort();

    // Pitfall: assigning through `ResMut` marks the resource as changed,
    // even when the new value equals the old one.
    naive.0 = below.clone();

    // Fix: only write (and mark as changed) when the value differs.
    low.set_if_neq(LowStock(below));
}
// ANCHOR_END: flag_low_stock

// ANCHOR: panels
fn naive_panel(low: Res<NaiveLowStock>, mut refreshes: ResMut<PanelRefreshes>) {
    if low.is_changed() {
        refreshes.naive += 1; // fires every single hour
    }
}

fn set_if_neq_panel(
    time: Res<Time>,
    low: Res<LowStock>,
    mut refreshes: ResMut<PanelRefreshes>,
) {
    if low.is_changed() {
        refreshes.set_if_neq += 1;
        println!("[h{:02}] low-stock panel: {:?}", hour_of(&time), low.0);
    }
}

/// Alternative fix when you cannot change the writer: remember what you saw.
fn local_compare_panel(
    low: Res<NaiveLowStock>,
    mut last_seen: Local<Option<Vec<Material>>>,
    mut refreshes: ResMut<PanelRefreshes>,
) {
    if last_seen.as_ref() != Some(&low.0) {
        *last_seen = Some(low.0.clone());
        refreshes.local_compare += 1;
    }
}
// ANCHOR_END: panels

// ANCHOR: close_shift
/// End-of-shift bookkeeping. An exclusive system: it has the whole World.
/// Since Bevy 0.20, `&mut World` may appear anywhere in the parameter list.
fn close_shift(mut shift: Local<u32>, world: &mut World) {
    let hour = hour_of(world.resource::<Time>());
    if hour == 0 || !hour.is_multiple_of(SHIFT_HOURS) {
        return;
    }
    *shift += 1;
    let delivered = world
        .query_filtered::<(), With<Delivered>>()
        .iter(world)
        .count();
    let stats = world.resource::<ProductionStats>();
    println!(
        "[h{hour:02}] shift {} closed: {} batches, {} starved, \
         archived orders: {delivered}",
        *shift, stats.batches, stats.starved
    );
    // Archive (despawn) every delivered order in one call.
    world.despawn_all::<With<Delivered>>();
}
// ANCHOR_END: close_shift

// ANCHOR: archived
/// `RemovedComponents` reports entities that lost a component (or were
/// despawned). The data itself is already gone.
fn log_archived_orders(mut removed: RemovedComponents<PurchaseOrder>) {
    let count = removed.read().count();
    if count > 0 {
        println!("      RemovedComponents<PurchaseOrder> reports {count} removal(s)");
    }
}
// ANCHOR_END: archived

fn stop_after_two_shifts(
    time: Res<Time>,
    refreshes: Res<PanelRefreshes>,
    mut exit: MessageWriter<AppExit>,
) {
    if hour_of(&time) >= SIMULATED_HOURS {
        println!(
            "panel refreshes over {SIMULATED_HOURS} h: naive={}, set_if_neq={}, \
             Local compare={}",
            refreshes.naive, refreshes.set_if_neq, refreshes.local_compare
        );
        exit.write(AppExit::Success);
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    /// Adds the plant of `main`, its reorder policy and one bin per material
    /// holding `stock`.
    fn stock_warehouse(world: &mut World, stock: [u32; 3]) {
        world.insert_resource(PlantConfig {
            materials: [
                spec(30, 40, 6, 160),
                spec(900, 150, 3, 600),
                spec(60, 10, 14, 30),
            ],
        });
        world.init_resource::<ReorderPolicy>();
        for (material, level) in MATERIALS.into_iter().zip(stock) {
            world.spawn((Bin { material }, StockLevel(level)));
        }
    }

    fn warehouse(stock: [u32; 3]) -> World {
        let mut world = World::new();
        stock_warehouse(&mut world, stock);
        world
    }

    fn stock_of(world: &mut World, material: Material) -> u32 {
        let mut bins = world.query::<(&Bin, &StockLevel)>();
        let (_, level) = bins
            .iter(world)
            .find(|(bin, _)| bin.material == material)
            .unwrap();
        level.0
    }

    #[test]
    fn reorder_point_covers_the_lead_time_plus_one_batch() {
        let world = warehouse([0; 3]);
        // Steel: 6 h lead time = 2 batches, plus one: 3 x 40.
        // Bolts: 3 h = 1 batch, plus one: 2 x 150. Paint: 14 h = 4 + 1 batches.
        assert_eq!(
            world.resource::<ReorderPolicy>().reorder_point,
            [120, 300, 50]
        );
    }

    #[test]
    fn delivery_books_goods_into_the_matching_bin() {
        let mut world = warehouse([10, 20, 30]);
        let order = world
            .spawn(PurchaseOrder {
                number: 1,
                material: Material::Bolts,
                quantity: 600,
            })
            .id();
        ReceiveDelivery { order }.apply(&mut world).unwrap();
        assert_eq!(stock_of(&mut world, Material::Steel), 10);
        assert_eq!(stock_of(&mut world, Material::Bolts), 620);
        assert_eq!(stock_of(&mut world, Material::Paint), 30);
        assert!(world.entity(order).contains::<Delivered>());
    }

    #[test]
    fn delivery_for_a_vanished_order_is_an_error() {
        let mut world = warehouse([10, 20, 30]);
        let order = world.spawn_empty().id();
        world.despawn(order);
        assert!(ReceiveDelivery { order }.apply(&mut world).is_err());
        assert_eq!(stock_of(&mut world, Material::Bolts), 20);
    }

    #[test]
    fn only_the_naive_panel_refreshes_when_nothing_changes() {
        let mut app = App::new();
        // Steel is below its reorder point and stays there.
        stock_warehouse(app.world_mut(), [100, 900, 60]);
        app.insert_resource(Time::<()>::default())
            .init_resource::<LowStock>()
            .init_resource::<NaiveLowStock>()
            .init_resource::<PanelRefreshes>()
            .add_systems(
                Update,
                (
                    flag_low_stock,
                    (naive_panel, set_if_neq_panel, local_compare_panel),
                )
                    .chain(),
            );
        for _ in 0..5 {
            app.update();
        }
        let refreshes = app.world().resource::<PanelRefreshes>();
        assert_eq!(refreshes.naive, 5);
        assert_eq!(refreshes.set_if_neq, 1);
        assert_eq!(refreshes.local_compare, 1);
        assert_eq!(app.world().resource::<LowStock>().0, [Material::Steel]);
    }

    #[test]
    fn the_press_takes_every_material_or_none() {
        // One run of `run_press` at hour 4, when a batch is due.
        let press_run = |stock: [u32; 3], maintenance: bool| {
            let mut world = warehouse(stock);
            let mut time = Time::<()>::default();
            time.advance_by(HOUR * 4);
            world.insert_resource(time);
            world.init_resource::<ProductionStats>();
            if maintenance {
                world.insert_resource(Maintenance);
            }
            world.run_system_once(run_press).unwrap();
            let stats = world.resource::<ProductionStats>();
            let runs = (stats.batches, stats.starved);
            (
                runs,
                MATERIALS.map(|material| stock_of(&mut world, material)),
            )
        };
        // A batch uses 40 steel, 150 bolts and 10 paint.
        assert_eq!(press_run([100, 900, 60], false), ((1, 0), [60, 750, 50]));
        // Too few bolts: the press is starved and takes nothing at all.
        assert_eq!(press_run([100, 100, 60], false), ((0, 1), [100, 100, 60]));
        // During maintenance the press is locked, whatever the stock.
        assert_eq!(press_run([100, 900, 60], true), ((0, 0), [100, 900, 60]));
    }

    #[test]
    fn hour_follows_the_virtual_clock() {
        let mut time = Time::<()>::default();
        time.advance_by(HOUR * 7 + HOUR / 2);
        assert_eq!(hour_of(&time), 7);
    }
}

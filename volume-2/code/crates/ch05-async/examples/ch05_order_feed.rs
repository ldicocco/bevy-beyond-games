// harness: headless
//! HTTP as messages: polling an MES for the shift's orders with
//! `bevy_http_client`.
//!
//! A stand-in for a manufacturing execution system (`mes.rs`) runs on a
//! thread and serves JSON over HTTP on localhost, so no network access is
//! needed. The app polls the current shift's order list a few times a
//! second, with a typed request whose response arrives as a
//! `TypedResponse<ShiftOrders>` message, and keeps one entity per order. It
//! starts the first released order with a POST that carries a JSON body and
//! is answered through an observer on the order's entity. One poll finds the
//! MES in maintenance (HTTP 503) and arrives as a `TypedResponseError`.
//!
//! Files: this one (the app) and `ch05_order_feed/mes.rs` (the server).
//!
//! Demonstrates: `HttpClientPlugin`, `HttpClient` (`get`, `post`, `headers`,
//! `json`, `try_with_type`, `try_build`), `register_request_type`, typed
//! responses and errors as messages, `HttpObserved` on an entity,
//! reconciling a response into entities.
//!
//! Run with: `cargo run -p ch05-async --example ch05_order_feed`

use std::collections::HashMap;
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use bevy_http_client::prelude::*;

#[path = "ch05_order_feed/mes.rs"]
mod mes;
use mes::{OrderLine, ShiftOrders, StartOrder, TOKEN};

const POLL_PERIOD: Duration = Duration::from_millis(300);
const POLLS: u32 = 4;
const STATION: &str = "press-1";

#[derive(Resource)]
struct MesUrl(String);

/// One production order of the current shift.
#[derive(Component)]
struct Order(OrderLine);

/// Maps order ids to entities, and remembers the polling state.
#[derive(Resource, Default)]
struct OrderBook {
    by_id: HashMap<String, Entity>,
    revision: Option<u32>,
    polls_sent: u32,
    in_flight: bool,
    started_one: bool,
}

// ANCHOR: poll
/// Sends a typed GET, unless the previous poll is still in flight.
fn poll_orders(
    url: Res<MesUrl>,
    mut book: ResMut<OrderBook>,
    mut requests: MessageWriter<TypedRequest<ShiftOrders>>,
) {
    if book.in_flight || book.polls_sent == POLLS {
        return;
    }
    let request = HttpClient::new()
        .get(format!("{}/api/shifts/current/orders", url.0))
        .headers(&[
            ("Authorization", &format!("Bearer {TOKEN}")),
            ("Accept", "application/json"),
        ])
        .try_with_type::<ShiftOrders>();
    match request {
        Ok(request) => {
            requests.write(request);
            book.in_flight = true;
            book.polls_sent += 1;
        }
        Err(error) => eprintln!("cannot build the request: {error}"),
    }
}
// ANCHOR_END: poll

// ANCHOR: on_orders
/// A typed response is a message. Reconcile it into one entity per order.
fn on_orders(
    mut responses: MessageReader<TypedResponse<ShiftOrders>>,
    mut book: ResMut<OrderBook>,
    mut orders: Query<&mut Order>,
    mut commands: Commands,
) {
    for response in responses.read() {
        book.in_flight = false;
        let list = response.inner();
        if book.revision == Some(list.revision) {
            println!(
                "poll {}: revision {}, unchanged",
                book.polls_sent, list.revision
            );
            continue;
        }
        println!(
            "poll {}: shift {}, revision {}, {} orders",
            book.polls_sent,
            list.shift,
            list.revision,
            list.orders.len()
        );
        book.revision = Some(list.revision);
        let mut stale: Vec<String> = book.by_id.keys().cloned().collect();
        for line in &list.orders {
            stale.retain(|id| id != &line.id);
            let entity = book.by_id.get(&line.id).copied();
            match entity.and_then(|e| orders.get_mut(e).ok()) {
                Some(mut order) => {
                    if order.0.status != line.status {
                        println!(
                            "  ~ {}  {} -> {}",
                            line.id, order.0.status, line.status
                        );
                    }
                    order.0 = line.clone();
                }
                None => {
                    println!(
                        "  + {}  {:<9} x{:>3}  due {}  {}",
                        line.id, line.product, line.quantity, line.due, line.status
                    );
                    let entity = commands.spawn(Order(line.clone())).id();
                    book.by_id.insert(line.id.clone(), entity);
                }
            }
        }
        for id in stale {
            println!("  - {id}  no longer in this shift");
            if let Some(entity) = book.by_id.remove(&id) {
                commands.entity(entity).despawn();
            }
        }
    }
}
// ANCHOR_END: on_orders

// ANCHOR: on_orders_error
/// Failures are messages too: transport errors, and bodies that do not
/// parse as `ShiftOrders`, such as an error document with HTTP 503.
fn on_orders_error(
    mut errors: MessageReader<TypedResponseError<ShiftOrders>>,
    mut book: ResMut<OrderBook>,
) {
    for error in errors.read() {
        book.in_flight = false;
        let keeping = book.revision.map(|r| format!("revision {r}"));
        let keeping = keeping.unwrap_or_else(|| "nothing".into());
        match &error.response {
            Some(response) => println!(
                "poll {}: MES answered HTTP {} {}; keeping {keeping}",
                book.polls_sent,
                response.status,
                response.text().unwrap_or("")
            ),
            None => {
                println!("poll {}: {}; keeping {keeping}", book.polls_sent, error.err)
            }
        }
    }
}
// ANCHOR_END: on_orders_error

// ANCHOR: start_order
/// Starts the first released order: a POST with a JSON body, whose answer
/// arrives as an entity event on the order's entity.
fn start_first_order(
    url: Res<MesUrl>,
    mut book: ResMut<OrderBook>,
    orders: Query<(Entity, &Order)>,
    mut requests: MessageWriter<HttpRequest>,
    mut commands: Commands,
) {
    if book.started_one {
        return;
    }
    let Some((entity, order)) = orders.iter().find(|(_, o)| o.0.status == "released")
    else {
        return;
    };
    let body = StartOrder {
        station: STATION.into(),
    };
    let request = HttpClient::new_with_entity(entity)
        .post(format!("{}/api/orders/{}/start", url.0, order.0.id))
        .headers(&[("Authorization", &format!("Bearer {TOKEN}"))])
        .json(&body)
        .try_build();
    if let Ok(request) = request {
        requests.write(request);
        commands.entity(entity).observe(on_start_answer);
        book.started_one = true;
    }
}

fn on_start_answer(answer: On<HttpObserved<HttpResponse>>, orders: Query<&Order>) {
    let response = answer.event().inner();
    // The MES confirms with a small JSON document; read its `status` field.
    let reply: Option<serde_json::Value> = response.json().ok();
    let status = reply.as_ref().and_then(|reply| reply["status"].as_str());
    if let Ok(order) = orders.get(answer.event_target()) {
        println!(
            "start {} at {STATION}: HTTP {}, MES says {}",
            order.0.id,
            response.status,
            status.unwrap_or("nothing")
        );
    }
}
// ANCHOR_END: start_order

fn exit_after_last_poll(book: Res<OrderBook>, mut exit: MessageWriter<AppExit>) {
    if book.polls_sent == POLLS && !book.in_flight {
        exit.write(AppExit::Success);
    }
}

// ANCHOR: main
fn main() {
    let mes = mes::start();
    App::new()
        .add_plugins(
            MinimalPlugins
                .set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(10))),
        )
        .add_plugins(HttpClientPlugin)
        // One message type per response type: TypedRequest<T>,
        // TypedResponse<T> and TypedResponseError<T>, and a system for them.
        .register_request_type::<ShiftOrders>()
        .insert_resource(MesUrl(format!("http://{}", mes.addr)))
        .init_resource::<OrderBook>()
        .add_systems(
            Update,
            (
                poll_orders.run_if(on_timer(POLL_PERIOD)),
                (on_orders, on_orders_error),
                start_first_order,
                exit_after_last_poll,
            )
                .chain(),
        )
        .run();
    println!("MES answered {} requests", mes.shutdown());
}
// ANCHOR_END: main

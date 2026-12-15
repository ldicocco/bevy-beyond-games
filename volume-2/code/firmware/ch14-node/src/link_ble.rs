//! The Bluetooth LE link: the node is a peripheral with a GATT server
//! (`trouble-host`, on `esp-radio`'s controller). One service, three
//! characteristics, carrying the same `postcard` messages as the other links:
//!
//! - `hello` (read): the node's `Hello`, too long for one notification;
//! - `messages` (notify): one `NodeMessage` per notification, 20 bytes at
//!   most, so they fit without negotiating a larger packet size;
//! - `commands` (write): one `HostMessage` per write.

use embassy_executor::Spawner;
use embassy_futures::join::join;
use embassy_futures::select::select;
use esp_hal::peripherals::BT;
use esp_radio::ble::controller::BleConnector;
use heapless::Vec;
use log::{info, warn};
use trouble_host::prelude::*;
use twin2_messages::{HostMessage, NodeMessage};

use crate::{INBOX, NODE_NAME, OUTBOX};

type BleController = ExternalController<BleConnector<'static>, 20>;

// ANCHOR: gatt
/// The node's GATT server: one service.
#[gatt_server]
struct Server {
    node: NodeService,
}

/// The UUIDs are the book's own (random, 128 bits): no standard service
/// carries these messages.
#[gatt_service(uuid = "8a2b1000-1d5e-4c86-9b1a-2f6c3e5d7a01")]
struct NodeService {
    #[characteristic(uuid = "8a2b1001-1d5e-4c86-9b1a-2f6c3e5d7a01", read)]
    hello: Vec<u8, 192>,
    #[characteristic(uuid = "8a2b1002-1d5e-4c86-9b1a-2f6c3e5d7a01", notify)]
    messages: Vec<u8, 20>,
    #[characteristic(uuid = "8a2b1003-1d5e-4c86-9b1a-2f6c3e5d7a01", write)]
    commands: Vec<u8, 20>,
}
// ANCHOR_END: gatt

/// The service's UUID in the advertisement, so that a central can scan for
/// it: the same UUID as above, in the radio's byte order (little-endian).
const SERVICE_UUID: [u8; 16] =
    0x8a2b1000_1d5e_4c86_9b1a_2f6c3e5d7a01_u128.to_le_bytes();

pub fn start(spawner: &Spawner, bt: BT<'static>) {
    // The Bluetooth controller allocates its buffers: give it a heap.
    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 64 * 1024);
    let connector = BleConnector::new(bt, Default::default()).expect("Bluetooth");
    spawner.spawn(ble_task(ExternalController::new(connector)).expect("ble task"));
}

// ANCHOR: ble_task
#[embassy_executor::task]
async fn ble_task(controller: BleController) {
    // A static random address, derived from the chip's MAC address.
    let mut address = [0u8; 6];
    address.copy_from_slice(esp_hal::efuse::base_mac_address().as_bytes());
    address[5] |= 0b1100_0000;
    let mut resources: HostResources<_, DefaultPacketPool, 1, 2> = HostResources::new();
    let stack = trouble_host::new(controller, &mut resources)
        .set_random_address(Address::random(address))
        .build();
    let mut runner = stack.runner();
    let mut peripheral = stack.peripheral();
    let server = Server::new_with_config(GapConfig::Peripheral(PeripheralConfig {
        name: NODE_NAME,
        appearance: &appearance::sensor::GENERIC_SENSOR,
    }))
    .expect("GATT server");
    let host = async {
        loop {
            if let Err(error) = runner.run().await {
                warn!("BLE host: {error:?}");
            }
        }
    };
    let connections = async {
        loop {
            match advertise(&mut peripheral, &server).await {
                Ok(connection) => {
                    info!("BLE: connected");
                    // Stale messages from before the connection: drop them,
                    // and let the node describe itself afresh.
                    while OUTBOX.try_receive().is_ok() {}
                    let _ = INBOX.try_send(HostMessage::Describe);
                    select(
                        commands(&server, &connection),
                        notify(&server, &connection),
                    )
                    .await;
                    info!("BLE: disconnected");
                }
                Err(error) => warn!("BLE: cannot advertise: {error:?}"),
            }
        }
    };
    join(host, connections).await;
}
// ANCHOR_END: ble_task

/// Advertises the node's name and service until a central connects.
async fn advertise<'values, 'server, C: Controller>(
    peripheral: &mut Peripheral<'values, C, DefaultPacketPool>,
    server: &'server Server<'values>,
) -> Result<GattConnection<'values, 'server, DefaultPacketPool>, BleHostError<C::Error>>
{
    let mut data = [0u8; 31];
    let len = AdStructure::encode_slice(
        &[
            AdStructure::Flags(LE_GENERAL_DISCOVERABLE | BR_EDR_NOT_SUPPORTED),
            AdStructure::CompleteServiceUuids128(&[SERVICE_UUID]),
            AdStructure::CompleteLocalName(NODE_NAME.as_bytes()),
        ],
        &mut data,
    )?;
    let advertiser = peripheral
        .advertise(
            &Default::default(),
            Advertisement::ConnectableScannableUndirected {
                adv_data: &data[..len],
                scan_data: &[],
            },
        )
        .await?;
    let connection = advertiser.accept().await?.with_attribute_server(server)?;
    Ok(connection)
}

// ANCHOR: commands
/// Writes from the application become messages for the scan task.
async fn commands(
    server: &Server<'_>,
    connection: &GattConnection<'_, '_, DefaultPacketPool>,
) {
    let commands = server.node.commands.handle;
    loop {
        match connection.next().await {
            GattConnectionEvent::Disconnected { .. } => return,
            GattConnectionEvent::Gatt { event } => {
                if let GattEvent::Write(write) = &event
                    && write.handle() == commands
                {
                    let decoded = write.with_data(|_, data| postcard::from_bytes(data));
                    match decoded {
                        Ok(message) => {
                            let _ = INBOX.try_send(message);
                        }
                        Err(_) => warn!("BLE: a command that does not decode"),
                    }
                }
                if let Ok(reply) = event.accept() {
                    reply.send().await;
                }
            }
            _ => {}
        }
    }
}

/// Messages from the scan task become notifications, except the `Hello`,
/// which the application reads.
async fn notify(
    server: &Server<'_>,
    connection: &GattConnection<'_, '_, DefaultPacketPool>,
) {
    loop {
        let message = OUTBOX.receive().await;
        let mut buf = [0u8; 192];
        let Ok(bytes) = postcard::to_slice(&message, &mut buf) else {
            continue;
        };
        let Ok(value) = Vec::from_slice(bytes) else {
            continue;
        };
        if let NodeMessage::Hello(_) = message {
            let _ = server.node.hello.set(server, &value);
            continue;
        }
        let Ok(value) = Vec::<u8, 20>::from_slice(&value) else {
            continue; // cannot happen: a test checks the sizes
        };
        if server
            .node
            .messages
            .notify(connection, &value, false)
            .await
            .is_err()
        {
            return;
        }
    }
}
// ANCHOR_END: commands

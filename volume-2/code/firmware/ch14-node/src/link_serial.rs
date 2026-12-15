//! The serial link: COBS frames on the chip's USB port (USB-Serial-JTAG).
//! The log goes to UART0 instead (feature `esp-println/uart`), so that text
//! never lands in the middle of a frame.

use embassy_executor::Spawner;
use embedded_io_async::Write;
use esp_hal::Async;
use esp_hal::peripherals::{GPIO19, GPIO20, USB_DEVICE};
use esp_hal::usb::usb_serial_jtag::{
    Config, UsbSerialJtag, UsbSerialJtagRx, UsbSerialJtagTx,
};
use log::warn;
use twin2_messages::HostMessage;
use twin2_messages::frame::{self, Deframer, MAX_FRAME};

use crate::{INBOX, OUTBOX};

/// The S3's USB port is on GPIO20 (D+) and GPIO19 (D-): the driver takes
/// them, so that nothing else uses them as pins.
pub fn start(
    spawner: &Spawner,
    usb: USB_DEVICE<'static>,
    dp: GPIO20<'static>,
    dm: GPIO19<'static>,
) {
    let (rx, tx) = UsbSerialJtag::new(usb, dp, dm, Config::default())
        .expect("the S3's USB pins")
        .into_async()
        .split();
    spawner.spawn(receive_task(rx).expect("receive task"));
    spawner.spawn(send_task(tx).expect("send task"));
}

// ANCHOR: receive_task
/// Bytes from the application, cut into frames, decoded, and queued for the
/// scan task. A frame that does not decode is dropped; the next zero byte
/// puts the reader back in step.
#[embassy_executor::task]
async fn receive_task(mut rx: UsbSerialJtagRx<'static, Async>) {
    let mut deframer = Deframer::<HostMessage>::new();
    let mut bytes = [0u8; 64];
    loop {
        // An async read has no timeout, so it never fails.
        let Ok(n) = rx.read_async(&mut bytes).await else {
            continue;
        };
        deframer.feed(&bytes[..n], |decoded| match decoded {
            Ok(message) => {
                if INBOX.try_send(message).is_err() {
                    warn!("inbox full: message dropped");
                }
            }
            Err(error) => warn!("bad frame: {error:?}"),
        });
    }
}
// ANCHOR_END: receive_task

// ANCHOR: send_task
/// Messages for the application, one COBS frame each. A zero goes first: it
/// ends whatever the boot ROM printed on this port before the firmware ran.
#[embassy_executor::task]
async fn send_task(mut tx: UsbSerialJtagTx<'static, Async>) {
    let _ = tx.write_all(&[0]).await;
    let mut buf = [0u8; MAX_FRAME];
    loop {
        let message = OUTBOX.receive().await;
        match frame::encode(&message, &mut buf) {
            Ok(frame) => {
                // Waits while no one reads the port; the scan task does not.
                // A write only fills the port's buffer: the flush sends it.
                let _ = tx.write_all(frame).await;
                let _ = tx.flush_async().await;
            }
            Err(error) => warn!("cannot encode {message:?}: {error:?}"),
        }
    }
}
// ANCHOR_END: send_task

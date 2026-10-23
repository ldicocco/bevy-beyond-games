//! The serial link: COBS frames on the chip's USB port (USB-Serial-JTAG).
//! The log goes to UART0 instead (feature `esp-println/uart`), so that text
//! never lands in the middle of a frame.

use embassy_executor::Spawner;
use embedded_io_async::{Read, Write};
use esp_hal::Async;
use esp_hal::peripherals::USB_DEVICE;
use esp_hal::usb::usb_serial_jtag::{UsbSerialJtag, UsbSerialJtagRx, UsbSerialJtagTx};
use log::warn;
use twin2_messages::HostMessage;
use twin2_messages::frame::{self, Deframer, MAX_FRAME};

use crate::{INBOX, OUTBOX};

pub fn start(spawner: &Spawner, usb: USB_DEVICE<'static>) {
    let (rx, tx) = UsbSerialJtag::new(usb).into_async().split();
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
        let Ok(n) = rx.read(&mut bytes).await;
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
    // The boot ROM's text can still fill the port's 64-byte buffer, and a
    // byte written into a full buffer is lost: wait until the host took it.
    let _ = tx.flush().await;
    let _ = tx.write_all(&[0]).await;
    let mut buf = [0u8; MAX_FRAME];
    loop {
        let message = OUTBOX.receive().await;
        match frame::encode(&message, &mut buf) {
            Ok(frame) => {
                // Waits while no one reads the port; the scan task does not.
                let _ = tx.write_all(frame).await;
            }
            Err(error) => warn!("cannot encode {message:?}: {error:?}"),
        }
    }
}
// ANCHOR_END: send_task

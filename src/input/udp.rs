//! Live messages from AIS-catcher, on this machine or another.

use std::io;
use std::net::{SocketAddr, UdpSocket};

use super::{InputError, MessageInput, MessageSink};
use crate::clock::Clock;

pub struct UdpInput {
    socket: UdpSocket,
}

impl UdpInput {
    pub fn bind(address: SocketAddr) -> io::Result<Self> {
        Ok(Self {
            socket: UdpSocket::bind(address)?,
        })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }
}

impl MessageInput for UdpInput {
    fn run(self: Box<Self>, _clock: &Clock, sink: &MessageSink) -> Result<(), InputError> {
        // The largest possible datagram.
        let mut buffer = vec![0; 65_535];
        loop {
            let length = self
                .socket
                .recv(&mut buffer)
                .map_err(|e| InputError::Failed(format!("can't receive over UDP: {e}")))?;
            let text = String::from_utf8_lossy(&buffer[..length]);
            for line in text.lines().filter(|line| !line.trim().is_empty()) {
                sink.send(line.to_owned())?;
            }
        }
    }
}

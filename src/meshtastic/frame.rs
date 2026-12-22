//! Framing of the Meshtastic client API: START1, START2, the length as a big
//! endian u16 and a protobuf.

use crate::link::Framing;

const START1: u8 = 0x94;
pub const START2: u8 = 0xc3;
const HEADER: usize = 4;
/// The firmware sends nothing longer; a header saying otherwise is noise.
const MAX_PAYLOAD: usize = 512;

/// Bytes outside a frame are dropped: on serial, the firmware prints its log
/// as plain text until a client talks to it.
#[derive(Default)]
pub struct Frames {
    buffer: Vec<u8>,
}

impl Framing for Frames {
    fn encode(payload: &[u8]) -> Vec<u8> {
        let len = u16::try_from(payload.len()).expect("requests are short");
        let mut frame = vec![START1, START2];
        frame.extend_from_slice(&len.to_be_bytes());
        frame.extend_from_slice(payload);
        frame
    }

    fn feed(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
        self.buffer.extend_from_slice(data);
        let mut frames = Vec::new();
        let mut at = 0;
        while let Some(start) = self.buffer[at..].iter().position(|&b| b == START1) {
            at += start;
            let rest = &self.buffer[at..];
            if rest.len() < HEADER {
                break;
            }
            let len = usize::from(u16::from_be_bytes([rest[2], rest[3]]));
            if rest[1] != START2 || len > MAX_PAYLOAD {
                at += 1;
                continue;
            }
            let Some(payload) = rest.get(HEADER..HEADER + len) else {
                break;
            };
            frames.push(payload.to_vec());
            at += HEADER + len;
        }
        if !self.buffer[at..].contains(&START1) {
            at = self.buffer.len();
        }
        self.buffer.drain(..at);
        frames
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_survive_noise_and_any_split() {
        let mut stream = b"INFO | booting\r\n\x94 stray".to_vec();
        stream.extend_from_slice(&[START2; 32]);
        stream.extend_from_slice(&Frames::encode(&[1]));
        stream.extend_from_slice(&[START1, START2, 0xff, 0xff]);
        stream.extend_from_slice(&[START1]);
        stream.extend_from_slice(&Frames::encode(&[7; 300]));
        stream.extend_from_slice(b"log\n");
        let expected = vec![vec![1], vec![7; 300]];

        assert_eq!(Frames::default().feed(&stream), expected);
        for size in [1, 3, 7] {
            let mut parser = Frames::default();
            let got: Vec<_> = stream.chunks(size).flat_map(|c| parser.feed(c)).collect();
            assert_eq!(got, expected);
            assert!(parser.buffer.is_empty());
        }
    }
}

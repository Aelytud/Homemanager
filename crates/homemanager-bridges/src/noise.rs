//! Encrypted transport of the `ESPHome` native API: `Noise_NNpsk0_25519_ChaChaPoly_SHA256`, with
//! the 32 byte key every board has under `api: encryption: key:`.

use anyhow::{Result, anyhow, bail};
use base64::Engine as _;
use snow::{Builder, HandshakeState, TransportState};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const PATTERN: &str = "Noise_NNpsk0_25519_ChaChaPoly_SHA256";
const PROLOGUE: &[u8] = b"NoiseAPIInit\0\0";
const MARK: u8 = 0x01;

pub fn decode_key(key: &str) -> Result<[u8; 32]> {
    base64::engine::general_purpose::STANDARD
        .decode(key.trim())
        .ok()
        .and_then(|k| <[u8; 32]>::try_from(k).ok())
        .ok_or_else(|| {
            anyhow!("the encryption key is not valid: it has 44 characters and ends with =")
        })
}

fn frame(payload: &[u8]) -> Result<Vec<u8>> {
    let len = u16::try_from(payload.len()).map_err(|_| anyhow!("message too large"))?;
    let mut out = vec![MARK];
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

/// Takes one complete frame off the front of `buf`.
fn take_frame(buf: &mut Vec<u8>) -> Result<Option<Vec<u8>>> {
    let Some(&mark) = buf.first() else {
        return Ok(None);
    };
    if mark != MARK {
        bail!("the board does not use encryption: leave the encryption key empty");
    }
    if buf.len() < 3 {
        return Ok(None);
    }
    let len = usize::from(u16::from_be_bytes([buf[1], buf[2]]));
    if buf.len() < 3 + len {
        return Ok(None);
    }
    let payload = buf[3..3 + len].to_vec();
    buf.drain(..3 + len);
    Ok(Some(payload))
}

async fn read_frame(r: &mut (impl AsyncRead + Unpin), buf: &mut Vec<u8>) -> Result<Vec<u8>> {
    let mut chunk = [0u8; 1024];
    loop {
        if let Some(f) = take_frame(buf)? {
            return Ok(f);
        }
        let n = r.read(&mut chunk).await?;
        if n == 0 {
            bail!("the board closed the connection during the handshake");
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

fn handshake(key: &[u8; 32], initiator: bool) -> Result<HandshakeState> {
    let builder = Builder::new(PATTERN.parse()?)
        .psk(0, key)?
        .prologue(PROLOGUE)?;
    Ok(if initiator {
        builder.build_initiator()?
    } else {
        builder.build_responder()?
    })
}

/// An encrypted session. Bytes that arrive go through [`Session::open`] frame by frame.
pub struct Session {
    state: TransportState,
}

impl Session {
    /// Runs the handshake as the client; `buf` keeps what was read beyond it.
    pub async fn connect<R, W>(
        key: &[u8; 32],
        r: &mut R,
        w: &mut W,
        buf: &mut Vec<u8>,
    ) -> Result<Self>
    where
        R: AsyncRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let mut hs = handshake(key, true)?;
        let mut msg = [0u8; 256];
        let n = hs.write_message(&[], &mut msg)?;
        let mut first = vec![0];
        first.extend_from_slice(&msg[..n]);
        let mut hello = frame(&[])?;
        hello.extend(frame(&first)?);
        w.write_all(&hello).await?;

        // The board names itself first, then answers the handshake.
        read_frame(r, buf).await?;
        let answer = read_frame(r, buf).await?;
        match answer.split_first() {
            Some((0, rest)) => {
                hs.read_message(rest, &mut msg)
                    .map_err(|_| anyhow!("wrong encryption key (password) for this board"))?;
            }
            Some((_, reason)) => {
                let reason = String::from_utf8_lossy(reason);
                if reason.contains("MAC") {
                    bail!("wrong encryption key (password) for this board");
                }
                bail!("the board refused the connection: {reason}");
            }
            None => bail!("the board sent an empty answer"),
        }
        Ok(Self {
            state: hs.into_transport_mode()?,
        })
    }

    pub fn seal(&mut self, msg_type: u64, payload: &[u8]) -> Result<Vec<u8>> {
        let kind = u16::try_from(msg_type)?;
        let len = u16::try_from(payload.len())?;
        let mut plain = Vec::with_capacity(payload.len() + 4);
        plain.extend_from_slice(&kind.to_be_bytes());
        plain.extend_from_slice(&len.to_be_bytes());
        plain.extend_from_slice(payload);
        let mut out = vec![0u8; plain.len() + 16];
        let n = self.state.write_message(&plain, &mut out)?;
        frame(&out[..n])
    }

    pub fn open(&mut self, buf: &mut Vec<u8>) -> Result<Option<(u64, Vec<u8>)>> {
        let Some(sealed) = take_frame(buf)? else {
            return Ok(None);
        };
        let mut plain = vec![0u8; sealed.len()];
        let n = self.state.read_message(&sealed, &mut plain)?;
        if n < 4 {
            bail!("message too short");
        }
        let kind = u16::from_be_bytes([plain[0], plain[1]]);
        Ok(Some((u64::from(kind), plain[4..n].to_vec())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn talks_to_an_encrypted_board() {
        let key = [7u8; 32];
        let (client, board) = tokio::io::duplex(4096);
        let server = tokio::spawn(async move {
            let (mut r, mut w) = tokio::io::split(board);
            let mut buf = Vec::new();
            assert_eq!(
                read_frame(&mut r, &mut buf).await.unwrap(),
                Vec::<u8>::new()
            );
            let first = read_frame(&mut r, &mut buf).await.unwrap();
            let mut hs = handshake(&key, false).unwrap();
            let mut msg = [0u8; 256];
            hs.read_message(&first[1..], &mut msg).unwrap();
            w.write_all(&frame(b"\x01board\0").unwrap()).await.unwrap();
            let n = hs.write_message(&[], &mut msg).unwrap();
            let mut answer = vec![0];
            answer.extend_from_slice(&msg[..n]);
            w.write_all(&frame(&answer).unwrap()).await.unwrap();
            let mut session = Session {
                state: hs.into_transport_mode().unwrap(),
            };
            let sealed = read_frame(&mut r, &mut buf).await.unwrap();
            let got = session.open(&mut frame(&sealed).unwrap()).unwrap().unwrap();
            assert_eq!(got, (1, b"hello".to_vec()));
        });
        let (mut r, mut w) = tokio::io::split(client);
        let mut buf = Vec::new();
        let mut session = Session::connect(&key, &mut r, &mut w, &mut buf)
            .await
            .unwrap();
        w.write_all(&session.seal(1, b"hello").unwrap())
            .await
            .unwrap();
        server.await.unwrap();
    }

    #[test]
    fn a_key_has_32_bytes() {
        assert!(decode_key("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").is_ok());
        assert!(decode_key("short").is_err());
    }
}

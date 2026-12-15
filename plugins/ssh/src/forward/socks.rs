//! RFC 1928 CONNECT for local applications. The SSH endpoint resolves names.
use std::{
    io,
    net::{Ipv4Addr, Ipv6Addr},
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub(super) async fn reply(stream: &mut (impl AsyncWrite + Unpin), code: u8) -> io::Result<()> {
    // The SSH channel does not expose a bound address.
    stream.write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0]).await
}

pub(super) async fn request(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
) -> io::Result<(String, u16)> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    if stream.read_u8().await? != 5 {
        return Err(invalid());
    }
    let count = stream.read_u8().await? as usize;
    let mut buffer = [0; 255];
    stream.read_exact(&mut buffer[..count]).await?;
    if !buffer[..count].contains(&0) {
        stream.write_all(&[5, 0xff]).await?;
        return Err(invalid());
    }
    stream.write_all(&[5, 0]).await?;
    let mut header = [0; 4];
    stream.read_exact(&mut header).await?;
    if header[..3] != [5, 1, 0] {
        reply(stream, 7).await?;
        return Err(invalid());
    }
    let host = match header[3] {
        1 => Ipv4Addr::from(stream.read_u32().await?).to_string(),
        4 => Ipv6Addr::from(stream.read_u128().await?).to_string(),
        3 => {
            let len = stream.read_u8().await? as usize;
            stream.read_exact(&mut buffer[..len]).await?;
            let Some(name) = std::str::from_utf8(&buffer[..len])
                .ok()
                .filter(|name| super::valid_destination(name))
            else {
                reply(stream, 8).await?;
                return Err(invalid());
            };
            name.to_owned()
        }
        _ => {
            reply(stream, 8).await?;
            return Err(invalid());
        }
    };
    let port = stream.read_u16().await?;
    if port == 0 {
        reply(stream, 1).await?;
        return Err(invalid());
    }
    Ok((host, port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn handshake_preserves_application_data_and_rejects_unsupported_requests() {
        let (mut client, mut server) = tokio::io::duplex(128);
        client
            .write_all(b"\x05\x01\x00\x05\x01\x00\x03\x07db.test\x01\xbbdata")
            .await
            .unwrap();
        assert_eq!(request(&mut server).await.unwrap(), ("db.test".into(), 443));
        let mut data = [0; 4];
        server.read_exact(&mut data).await.unwrap();
        assert_eq!(&data, b"data");
        for (frame, status) in [
            (&[5, 1, 2][..], 255),
            (&[5, 1, 0, 5, 3, 0, 1], 7),
            (&[5, 1, 0, 5, 1, 0, 3, 0], 8),
            (&[5, 1, 0, 5, 1, 0, 1, 127, 0, 0, 1, 0, 0], 1),
        ] {
            let (mut client, mut server) = tokio::io::duplex(128);
            client.write_all(frame).await.unwrap();
            client.shutdown().await.unwrap();
            assert!(request(&mut server).await.is_err());
            drop(server);
            let mut answer = Vec::new();
            client.read_to_end(&mut answer).await.unwrap();
            assert_eq!(answer[if status == 255 { 1 } else { 3 }], status);
        }
    }
}

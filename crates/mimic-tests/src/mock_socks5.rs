use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub struct MockSocks5Proxy {
    pub port: u16,
    pub hits: Arc<AtomicUsize>,
}

pub async fn spawn_socks5_auth_server(
    expected_user: &str,
    expected_pass: &str,
) -> MockSocks5Proxy {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_bg = Arc::clone(&hits);
    let user = expected_user.to_string();
    let pass = expected_pass.to_string();

    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let hits_conn = Arc::clone(&hits_bg);
            let u = user.clone();
            let p = pass.clone();
            tokio::spawn(async move {
                let _ = handle_socks5_conn(stream, &u, &p, &hits_conn).await;
            });
        }
    });

    MockSocks5Proxy { port, hits }
}

async fn handle_socks5_conn(
    mut client: TcpStream,
    expected_user: &str,
    expected_pass: &str,
    hits: &AtomicUsize,
) -> std::io::Result<()> {
    let mut head = [0u8; 2];
    client.read_exact(&mut head).await?;
    if head[0] != 0x05 {
        return Ok(());
    }
    let mut methods = vec![0u8; head[1] as usize];
    client.read_exact(&mut methods).await?;
    if !methods.contains(&0x02) {
        client.write_all(&[0x05, 0xFF]).await?;
        return Ok(());
    }
    client.write_all(&[0x05, 0x02]).await?;

    let mut auth_ver = [0u8; 2];
    client.read_exact(&mut auth_ver).await?;
    let mut user_buf = vec![0u8; auth_ver[1] as usize];
    client.read_exact(&mut user_buf).await?;
    let mut plen = [0u8; 1];
    client.read_exact(&mut plen).await?;
    let mut pass_buf = vec![0u8; plen[0] as usize];
    client.read_exact(&mut pass_buf).await?;

    if auth_ver[0] != 0x01
        || user_buf != expected_user.as_bytes()
        || pass_buf != expected_pass.as_bytes()
    {
        client.write_all(&[0x01, 0x01]).await?;
        return Ok(());
    }
    client.write_all(&[0x01, 0x00]).await?;

    let mut req = [0u8; 4];
    if client.read_exact(&mut req).await.is_err() {
        return Ok(());
    }
    if req[0] != 0x05 || req[1] != 0x01 {
        client
            .write_all(&[0x05, 0x07, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
            .await?;
        return Ok(());
    }

    let target_host = match req[3] {
        0x01 => {
            let mut ip = [0u8; 4];
            client.read_exact(&mut ip).await?;
            Ipv4Addr::from(ip).to_string()
        }
        0x03 => {
            let mut dlen = [0u8; 1];
            client.read_exact(&mut dlen).await?;
            let mut dom = vec![0u8; dlen[0] as usize];
            client.read_exact(&mut dom).await?;
            String::from_utf8_lossy(&dom).to_string()
        }
        0x04 => {
            let mut ip = [0u8; 16];
            client.read_exact(&mut ip).await?;
            Ipv6Addr::from(ip).to_string()
        }
        _ => return Ok(()),
    };
    let mut port_buf = [0u8; 2];
    client.read_exact(&mut port_buf).await?;
    let target_port = u16::from_be_bytes(port_buf);

    let mut upstream = match TcpStream::connect((target_host.as_str(), target_port)).await {
        Ok(s) => s,
        Err(_) => {
            client
                .write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await?;
            return Ok(());
        }
    };

    hits.fetch_add(1, Ordering::SeqCst);
    client
        .write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
        .await?;
    let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
    Ok(())
}

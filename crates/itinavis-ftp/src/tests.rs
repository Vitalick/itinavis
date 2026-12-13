use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::Duration,
};

fn server(
    run: impl FnOnce(BufReader<TcpStream>) + Send + 'static,
) -> (String, thread::JoinHandle<()>) {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = socket.local_addr().unwrap().to_string();
    let task = thread::spawn(move || {
        let (control, _) = socket.accept().unwrap();
        control
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        run(BufReader::new(control));
    });
    (address, task)
}
fn command(server: &mut BufReader<TcpStream>, request: &str, reply: &str) {
    let mut line = String::new();
    server.read_line(&mut line).unwrap();
    assert_eq!(line, format!("{request}\r\n"));
    server
        .get_mut()
        .write_all(format!("{reply}\r\n").as_bytes())
        .unwrap();
}
fn login(server: &mut BufReader<TcpStream>) {
    server
        .get_mut()
        .write_all(b"220-Welcome\r\n220 Ready\r\n")
        .unwrap();
    command(server, "USER anonymous", "331 Password");
    command(server, "PASS anonymous@", "230 Logged in");
    command(server, "TYPE I", "200 Binary");
}
fn passive(server: &mut BufReader<TcpStream>, fallback: bool) -> TcpStream {
    let data = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = data.local_addr().unwrap().port();
    if fallback {
        command(server, "EPSV", "502 Unsupported");
        // The advertised host must be ignored, even when it is syntactically valid.
        command(
            server,
            "PASV",
            &format!(
                "227 Entering Passive Mode (192,0,2,4,{},{})",
                port / 256,
                port % 256
            ),
        );
    } else {
        command(
            server,
            "EPSV",
            &format!("229 Entering Extended Passive Mode (|||{port}|)"),
        );
    }
    data.accept().unwrap().0
}

#[test]
fn pasv_pins_the_peer_address_and_accepts_utf8_listing() {
    let (address, task) = server(|mut server| {
        login(&mut server);
        let mut data = passive(&mut server, true);
        command(&mut server, "MLSD /путь", "150 Ready");
        data.write_all("type=file;size=3; имя.txt\r\n".as_bytes())
            .unwrap();
        drop(data);
        server.get_mut().write_all(b"226 Complete\r\n").unwrap();
    });
    let root = connect(&format!("ftp://{address}/путь"), "", "", true).unwrap();
    let entries = root.source.list_tree(&root.path).unwrap();
    assert_eq!(entries[0].path, Path::new("/имя.txt"));
    assert_eq!(entries[0].size, Some(3));
    task.join().unwrap();
}

#[test]
fn a_complete_data_stream_cannot_hide_a_failed_final_reply() {
    for success in [true, false] {
        let (address, task) = server(move |mut server| {
            login(&mut server);
            let mut data = passive(&mut server, false);
            command(&mut server, "RETR /file", "150 Ready");
            data.write_all(b"body").unwrap();
            drop(data);
            let status: &[u8] = if success {
                b"226 Complete\r\n"
            } else {
                b"426 Aborted\r\n"
            };
            server.get_mut().write_all(status).unwrap();
        });
        let root = connect(&format!("ftp://{address}"), "", "", true).unwrap();
        let mut data = root.source.open(Path::new("/file")).unwrap();
        let mut buf = vec![];
        assert_eq!(data.read_to_end(&mut buf).is_ok(), success);
        assert_eq!(buf, b"body");
        task.join().unwrap();
    }
}

#[test]
fn explicit_ftps_must_never_fall_back_to_cleartext_login() {
    let (address, task) = server(move |mut server| {
        server.get_mut().write_all(b"220 Ready\r\n").unwrap();
        command(&mut server, "AUTH TLS", "502 Unsupported");
        let mut line = String::new();
        assert_eq!(server.read_line(&mut line).unwrap(), 0);
    });
    let root = connect(&format!("ftps://{address}/"), "test", "secret", true).unwrap();
    assert!(root.source.list(&root.path).is_err());
    task.join().unwrap();
}

#[test]
fn rejects_ambiguous_names_and_commands_before_connecting() {
    for url in [
        "ftp://h/a/../b",
        "ftp://h/%2e%2e/b",
        "ftps://u:pw@h/",
        "ftp://h/a%0d%0aQUIT",
        "ftp://h/a%2fb",
    ] {
        assert!(connect(url, "", "", true).is_err());
    }
    assert!(connect("ftp://h/", "user\nQUIT", "", true).is_err());
    assert!(connect("ftp://h/", "user", "", false).is_err());
    let root = connect("ftpsi://[::1]/", "user", "", true).unwrap();
    assert_eq!(root.source.transfer_endpoint().unwrap().1, 990);
}

use super::*;
use russh_sftp::{
    protocol::{File, Handle, Name, Status},
    server,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering::SeqCst},
};

#[derive(Default)]
struct Calls {
    pages: AtomicUsize,
    closed: AtomicUsize,
}
struct Server(Arc<Calls>, usize);

impl server::Handler for Server {
    type Error = StatusCode;
    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }

    async fn opendir(&mut self, id: u32, handle: String) -> Result<Handle, StatusCode> {
        self.1 = 0;
        Ok(Handle { id, handle })
    }
    async fn readdir(&mut self, id: u32, handle: String) -> Result<Name, StatusCode> {
        self.0.pages.fetch_add(1, SeqCst);
        self.1 += 1;
        if handle == "/bad" {
            return Ok(Name {
                id,
                files: vec![File::dummy("a/b")],
            });
        }
        let name = match self.1 {
            1 => "b",
            2 => "a",
            _ => return Err(StatusCode::Eof),
        };
        Ok(Name {
            id,
            files: vec![File::dummy("."), File::dummy(".."), File::dummy(name)],
        })
    }
    async fn close(&mut self, id: u32, _: String) -> Result<Status, StatusCode> {
        self.0.closed.fetch_add(1, SeqCst);
        Ok(Status {
            id,
            status_code: StatusCode::Ok,
            error_message: String::new(),
            language_tag: String::new(),
        })
    }
}

#[tokio::test]
async fn cancelled_pages_close_their_handle_and_keep_the_same_session_usable() {
    let calls = Arc::new(Calls::default());
    let (client, remote) = tokio::io::duplex(8192);
    server::run(remote, Server(calls.clone(), 0)).await;
    let channel = super::super::Session::new(client).await.unwrap();
    let session = channel.raw;
    let cancelled = read(&session, Path::new("/large"), &|| {
        if calls.pages.load(SeqCst) != 0 {
            Err(io::ErrorKind::Interrupted.into())
        } else {
            Ok(())
        }
    })
    .await;
    assert!(matches!(cancelled, Err(e) if e.kind() == io::ErrorKind::Interrupted));
    assert_eq!(calls.pages.load(SeqCst), 1);
    assert_eq!(calls.closed.load(SeqCst), 1);
    assert!(read(&session, Path::new("/bad"), &|| Ok(())).await.is_err());
    assert_eq!(calls.closed.load(SeqCst), 2);
    let entries = read(&session, Path::new("/next"), &|| Ok(()))
        .await
        .unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].path, Path::new("/next/a"));
    assert_eq!(entries[1].path, Path::new("/next/b"));
    assert_eq!(calls.closed.load(SeqCst), 3);
}

use super::*;
use russh_sftp::{
    protocol::{Data, Handle, Status},
    server,
};
use std::sync::Mutex;

#[derive(Default)]
struct State {
    data: Vec<u8>,
    closed: Vec<String>,
    removed: Vec<String>,
}
struct Server(Arc<Mutex<State>>);
fn ok(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: String::new(),
        language_tag: String::new(),
    }
}
impl server::Handler for Server {
    type Error = StatusCode;
    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }
    async fn open(
        &mut self,
        id: u32,
        handle: String,
        flags: OpenFlags,
        attrs: FileAttributes,
    ) -> Result<Handle, StatusCode> {
        if flags.contains(OpenFlags::WRITE) {
            assert!(flags.contains(OpenFlags::CREATE | OpenFlags::EXCLUDE));
            assert_eq!(attrs.permissions, Some(0o600));
        }
        if handle == "/exists" {
            return Err(StatusCode::Failure);
        }
        Ok(Handle { id, handle })
    }
    async fn read(
        &mut self,
        id: u32,
        _: String,
        offset: u64,
        len: u32,
    ) -> Result<Data, StatusCode> {
        let state = self.0.lock().unwrap();
        let data = state
            .data
            .get(offset as usize..)
            .filter(|v| !v.is_empty())
            .ok_or(StatusCode::Eof)?;
        Ok(Data {
            id,
            data: data[..data.len().min(len as usize).min(7)].to_vec(),
        })
    }
    async fn write(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status, StatusCode> {
        if handle == "/fail" && offset > 0 {
            return Err(StatusCode::Failure);
        }
        let mut state = self.0.lock().unwrap();
        assert!(data.len() <= 13);
        let end = offset as usize + data.len();
        if end > state.data.len() {
            state.data.resize(end, 0);
        }
        state.data[offset as usize..end].copy_from_slice(&data);
        Ok(ok(id))
    }
    async fn close(&mut self, id: u32, handle: String) -> Result<Status, StatusCode> {
        self.0.lock().unwrap().closed.push(handle);
        Ok(ok(id))
    }
    async fn remove(&mut self, id: u32, path: String) -> Result<Status, StatusCode> {
        self.0.lock().unwrap().removed.push(path);
        Ok(ok(id))
    }
}

fn setup() -> (Arc<Runtime>, Session, Arc<Mutex<State>>) {
    let rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap(),
    );
    let state = Arc::new(Mutex::new(State::default()));
    let mut session = rt.block_on(async {
        let (client, remote) = tokio::io::duplex(8192);
        server::run(remote, Server(state.clone())).await;
        Session::new(client).await.unwrap()
    });
    session.limits.read_len = Some(37);
    session.limits.write_len = Some(13);
    (rt, session, state)
}

#[test]
fn short_reads_and_bounded_writes_preserve_offsets_and_close_handles() {
    let (rt, session, state) = setup();
    let data: Vec<_> = (0..=255u8).cycle().take(947).collect();
    session.upload(&rt, "/part", &mut data.as_slice()).unwrap();
    let mut reader = session.reader(rt.clone(), "/part".into()).unwrap();
    let mut out = Vec::new();
    reader.read_to_end(&mut out).unwrap();
    assert_eq!(data, out);
    assert_eq!(reader.read(&mut [0]).unwrap(), 0);
    assert_eq!(state.lock().unwrap().closed, ["/part", "/part"]);
}

#[test]
fn failed_write_is_acknowledged_and_never_removes_an_existing_name() {
    let (rt, session, state) = setup();
    for file in ["/exists", "/fail"] {
        assert!(session.upload(&rt, file, &mut &[0; 96][..]).is_err());
    }
    let state = state.lock().unwrap();
    assert_eq!(state.closed, ["/fail"]);
    assert_eq!(state.removed, ["/fail"]);
}

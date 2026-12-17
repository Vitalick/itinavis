use super::*;
use std::{
    any::Any,
    collections::HashMap,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

type Value = Arc<dyn Any + Send + Sync>;
type Stream = Mutex<Box<dyn Read + Send>>;
static VALUES: LazyLock<Mutex<HashMap<u64, Value>>> = LazyLock::new(Mutex::default);
static NEXT: AtomicU64 = AtomicU64::new(1);

/// Allocate an opaque ID local to this module. The host must eventually
/// relinquish the ID, even when it discards a pending connection.
pub fn store<T: Any + Send + Sync>(value: T) -> u64 {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    VALUES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id, Arc::new(value));
    id
}

pub fn release(id: u64) {
    // Drop outside the table lock. Closing a stream may block or reenter.
    let old = VALUES.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    drop(old);
}

pub fn get<T: Any + Send + Sync>(id: u64) -> io::Result<Arc<T>> {
    let item = VALUES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id)
        .cloned();
    item.and_then(|v| v.downcast().ok()).ok_or_else(invalid)
}

pub enum Reply {
    Json(Vec<u8>),
    Handle(u64),
    Count(usize),
}

impl Reply {
    pub fn json(value: impl Serialize) -> io::Result<Self> {
        serde_json::to_vec(&value)
            .map(Self::Json)
            .map_err(|_| invalid())
    }

    pub fn object<T: Any + Send + Sync>(value: T) -> io::Result<Self> {
        Ok(Self::Handle(store(value)))
    }

    pub fn reader(stream: Box<dyn Read + Send>) -> io::Result<Self> {
        Self::object(Mutex::new(stream))
    }
}

struct Upload<'a>(&'a Call);
impl Read for Upload<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // SAFETY: the provider's caller owns context for this blocking call;
        // the byte buffer is exclusively borrowed only for this callback.
        let n = unsafe { (self.0.read)(self.0.context, buf.as_mut_ptr(), buf.len()) };
        if n > buf.len() {
            return Err(io::Error::other("File input callback failed"));
        }
        Ok(n)
    }
}

impl Call {
    fn progress(&self, n: u64) -> io::Result<()> {
        // SAFETY: invoked synchronously, with no outstanding callback.
        if unsafe { (self.progress)(self.context, n) } {
            Ok(())
        } else {
            Err(ErrorKind::Interrupted.into())
        }
    }

    fn send(&self, bytes: &[u8]) {
        // SAFETY: the slice lives until the synchronous callback copies it.
        unsafe { (self.reply)(self.context, bytes.as_ptr(), bytes.len()) }
    }

    fn file(&self, request: Request) -> io::Result<Reply> {
        let location = get::<Location>(self.handle)?;
        let fs = &location.source;
        use Request::*;
        let versions = || location.version_store();
        match request {
            Describe => Reply::json(Descriptor {
                path: location.path.clone(),
                endpoint: fs
                    .transfer_endpoint()
                    .map(|(host, port)| (host.to_owned(), port)),
                publication: fs.publication(),
                elevated: fs.is_elevated(),
                virtual_directories: fs.virtual_directories(),
                versions: fs.versions().is_some(),
                recycle: fs.can_recycle(),
                checked_page: true,
                tree_updates: true,
                search_text: true,
                du_summary: true,
                scan_diagnostics: true,
            }),
            Resolve(uri) => Reply::json(fs.resolve_uri(&uri)),
            Storage(p) => Reply::json(fs.storage_path(&p)),
            Display(p) => Reply::json(fs.display_path(&p)),
            Name(p) => Reply::json(fs.transfer_name(&p)?.into_string().map_err(|_| invalid())?),
            Child(p, name) => Reply::json(fs.child(&p, OsStr::new(&name))?),
            List(p) => Reply::json(fs.list(&p)?),
            Page(p, cursor) => Reply::json(fs.list_page(&p, cursor.as_deref())?),
            CheckedPage(p, cursor) => {
                let page = fs.list_page_checked(&p, cursor.as_deref(), &|| self.progress(0))?;
                self.progress(0)?;
                Reply::json(page)
            }
            Finish(mut entries) => {
                fs.finish_listing(&mut entries)?;
                Reply::json(entries)
            }
            Tree(p) => Reply::json(fs.list_tree(&p)?),
            DuSummary(p) => Reply::json(fs.du_summary(&p, &|| self.progress(0))?),
            Flat(p) => Reply::json(fs.flat_tree(&p, &|| self.progress(0))?),
            SearchText(root, paths, text, case) => {
                let result = fs.search_text(&root, &paths, &text, case, &|| self.progress(0))?;
                self.progress(0)?;
                Reply::json(result)
            }
            ProbeDu(p) => Reply::json(fs.probe_du(&p, &|| self.progress(0))?),
            ProbeText(root, paths, text, case) => {
                let result = fs.probe_text(&root, &paths, &text, case, &|| self.progress(0))?;
                self.progress(0)?;
                Reply::json(result)
            }
            ProbeTree(p, levels, false) => {
                Reply::json(fs.probe_tree(&p, levels, &|| self.progress(0), None)?)
            }
            query @ (FlatObserved(_) | ProbeTree(_, _, true)) => {
                // Both callbacks run on this thread. Batch rows between
                // cancellation checks to avoid a round trip for every file.
                let pending = std::cell::RefCell::new(Vec::new());
                let check = || {
                    let mut batch = pending.borrow_mut();
                    if !batch.is_empty() {
                        self.send(&serde_json::to_vec(&*batch).map_err(|_| invalid())?);
                        batch.clear();
                    }
                    self.progress(0)
                };
                let mut report = |update| pending.borrow_mut().push(update);
                let reply = match query {
                    FlatObserved(p) => {
                        Reply::json(fs.flat_tree_observed(&p, &check, &mut report)?)
                    }
                    ProbeTree(p, levels, _) => {
                        Reply::json(fs.probe_tree(&p, levels, &check, Some(&mut report))?)
                    }
                    _ => unreachable!(),
                };
                if !pending.borrow().is_empty() {
                    check()?;
                }
                reply
            }
            Link(p) => Reply::json(fs.is_link(&p)?),
            Info(p) => Reply::json(fs.transfer_info(&p)?),
            Identity(p) => Reply::json(fs.transfer_id(&p)?),
            Copy(from, to, expected) => Reply::json(fs.copy_new_checked(&from, &to, expected)?),
            SessionCopy(id, from, to) => {
                let other = get::<Location>(id)?;
                Reply::json(
                    fs.copy_from_session(other.source.as_ref(), &from, &to, &mut |n| {
                        self.progress(n)
                    })?,
                )
            }
            Open(p) => Reply::reader(fs.open(&p)?),
            OpenChecked(p, id) => Reply::reader(fs.open_checked(&p, id)?),
            Preview(p, limit) => Reply::reader(fs.preview(&p, limit)?),
            History(p, cursor) => Reply::json(versions()?.history(&p, cursor.as_deref())?),
            Revision(p, rev, limit) => Reply::reader(versions()?.read_revision(&p, &rev, limit)?),
            Properties(p, rev) => Reply::json(versions()?.properties(&p, &rev)?),
            Tags(p, rev) => Reply::json(versions()?.tags(&p, &rev)?),
            operation => {
                match operation {
                    SetInfo(p, info, time, attrs) => fs.set_file_info(&p, &info, time, attrs)?,
                    Write(p) => fs.write_new(&p, &mut Upload(self))?,
                    Publish(p, id) => fs.publish(&p, id, &mut Upload(self))?,
                    Mkdir(p) => fs.create_dir(&p)?,
                    Rename(from, to) => fs.rename_new(&from, &to)?,
                    Replace(from, to) => fs.replace_file(&from, &to)?,
                    Remove(p, kind) => fs.remove(&p, kind)?,
                    RemoveChecked(p, kind, id) => fs.remove_checked(&p, kind, id)?,
                    Recycle(p) => fs.recycle(&p)?,
                    Restore(p, selected, current) => {
                        versions()?.restore(&p, &selected, &current)?
                    }
                    _ => return Err(ErrorKind::Unsupported.into()),
                }
                Reply::json(())
            }
        }
    }
}

type Extension = fn(u64, &[u8]) -> io::Result<Reply>;

/// # Safety
/// Caller provides a live v1 call with valid buffers, lengths and callbacks
/// for the duration of this function. Calls using the same reader serialize.
#[doc(hidden)]
pub unsafe fn dispatch(ptr: *mut Call, extension: Extension) -> u32 {
    if ptr.is_null() {
        return 1;
    }
    // SAFETY: the host grants this function exclusive use of the call.
    let call = unsafe { &mut *ptr };
    let run = || -> io::Result<Reply> {
        match call.operation {
            EXTENSION | FILE => {
                if call.request.is_null() || call.length > isize::MAX as usize {
                    return Err(invalid());
                }
                // SAFETY: the immutable bytes are valid for this call only.
                let input = unsafe { std::slice::from_raw_parts(call.request, call.length) };
                if call.operation == EXTENSION {
                    extension(call.handle, input)
                } else {
                    call.file(serde_json::from_slice(input).map_err(|_| invalid())?)
                }
            }
            READ => {
                if call.buffer.is_null() || call.capacity > isize::MAX as usize {
                    return Err(invalid());
                }
                // SAFETY: host lends its initialized Read buffer exclusively.
                let buf = unsafe { std::slice::from_raw_parts_mut(call.buffer, call.capacity) };
                let stream = get::<Stream>(call.handle)?;
                let n = stream.lock().map_err(|_| invalid())?.read(buf)?;
                Ok(Reply::Count(n))
            }
            RELEASE => {
                release(call.handle);
                Ok(Reply::Count(0))
            }
            _ => Err(ErrorKind::Unsupported.into()),
        }
    };
    match catch_unwind(AssertUnwindSafe(run)) {
        Ok(Ok(reply)) => {
            match reply {
                Reply::Json(bytes) => call.send(&zeroize::Zeroizing::new(bytes)),
                Reply::Handle(id) => call.result = id,
                Reply::Count(n) => call.result = n as u64,
            }
            0
        }
        Ok(Err(err)) => {
            call.send(err.to_string().as_bytes());
            1 + ERRORS
                .iter()
                .position(|&k| k == err.kind())
                .unwrap_or_default() as u32
        }
        Err(_) => 1,
    }
}

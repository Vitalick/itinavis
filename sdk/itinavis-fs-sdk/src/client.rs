use super::*;
use itinavis_plugins::Plugin;
use zeroize::Zeroizing;

#[cfg(test)]
mod tests;

#[derive(Default)]
struct Context<'a> {
    output: Vec<u8>,
    input: Option<&'a mut dyn Read>,
    advance: Option<&'a mut dyn FnMut(u64) -> io::Result<()>>,
    tree: Option<&'a mut dyn FnMut(TreeUpdate)>,
    failure: Option<io::Error>,
}

unsafe extern "C" fn reply(ptr: *mut c_void, data: *const u8, len: usize) {
    // SAFETY: this is the synchronous context passed to Client::invoke.
    let cx = unsafe { &mut *ptr.cast::<Context<'_>>() };
    if data.is_null() || len > isize::MAX as usize || cx.output.try_reserve(len).is_err() {
        cx.failure = Some(invalid());
        return;
    }
    // SAFETY: the provider keeps the reply buffer live during this callback.
    cx.output
        .extend_from_slice(unsafe { std::slice::from_raw_parts(data, len) });
}

unsafe extern "C" fn input(ptr: *mut c_void, data: *mut u8, len: usize) -> usize {
    // SAFETY: the client supplies the live context on its invoking thread.
    let cx = unsafe { &mut *ptr.cast::<Context<'_>>() };
    if data.is_null() || len > isize::MAX as usize || cx.failure.is_some() {
        return CALLBACK_FAILED;
    }
    let result = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: provider lends an initialized, exclusive buffer during the callback.
        let buf = unsafe { std::slice::from_raw_parts_mut(data, len) };
        cx.input.as_mut().ok_or_else(invalid)?.read(buf)
    }));
    match result {
        Ok(Ok(n)) if n <= len => n,
        result => {
            cx.failure = Some(result.ok().and_then(Result::err).unwrap_or_else(invalid));
            CALLBACK_FAILED
        }
    }
}

unsafe extern "C" fn progress(ptr: *mut c_void, n: u64) -> bool {
    // SAFETY: the client supplies the live context on its invoking thread.
    let cx = unsafe { &mut *ptr.cast::<Context<'_>>() };
    if cx.failure.is_some() {
        return false;
    }
    match catch_unwind(AssertUnwindSafe(|| {
        cx.advance.as_mut().ok_or_else(invalid)?(n)?;
        // FlatObserved uses each progress call as a frame boundary. Only
        // the final listing (or diagnostic) remains for Client::invoke.
        if let Some(report) = &mut cx.tree
            && !cx.output.is_empty()
        {
            let batch: Vec<TreeUpdate> =
                serde_json::from_slice(&cx.output).map_err(|_| invalid())?;
            cx.output.clear();
            for update in batch {
                report(update);
            }
        }
        Ok(())
    })) {
        Ok(Ok(())) => true,
        Ok(Err(err)) => {
            cx.failure = Some(err);
            false
        }
        Err(_) => {
            cx.failure = Some(invalid());
            false
        }
    }
}

#[derive(Clone, Copy)]
pub struct Client {
    plugin: Plugin,
    invoke: Invoke,
}

impl Client {
    pub fn new(plugin: Plugin) -> io::Result<Self> {
        itinavis_plugins::require(plugin)?;
        // SAFETY: the versioned export has the fixed Invoke signature and
        // loaded providers stay alive for the process lifetime.
        let invoke =
            unsafe { itinavis_plugins::native_symbol::<Invoke>(plugin, b"itinavis_fs_v1\0") }
                .ok_or_else(|| {
                    io::Error::new(ErrorKind::Unsupported, "Missing filesystem plugin ABI v1")
                })?;
        Ok(Self { plugin, invoke })
    }

    fn invoke(
        self,
        id: u64,
        operation: u32,
        bytes: &[u8],
        buffer: &mut [u8],
        cx: &mut Context<'_>,
    ) -> io::Result<u64> {
        let mut call = Call {
            operation,
            handle: id,
            request: bytes.as_ptr(),
            length: bytes.len(),
            buffer: buffer.as_mut_ptr(),
            capacity: buffer.len(),
            context: std::ptr::from_mut(cx).cast(),
            reply,
            read: input,
            progress,
            result: 0,
        };
        // SAFETY: call and buffers remain alive for the duration of this
        // synchronous invocation. Input callbacks never run concurrently.
        let status = unsafe { (self.invoke)(&mut call) };
        if let Some(err) = cx.failure.take() {
            return Err(err);
        }
        if status != 0 {
            let kind = ERRORS
                .get(status as usize - 1)
                .copied()
                .unwrap_or(ErrorKind::Other);
            if cx.output.is_empty() {
                return Err(kind.into());
            }
            return Err(io::Error::new(
                kind,
                String::from_utf8_lossy(&cx.output).into_owned(),
            ));
        }
        Ok(call.result)
    }

    fn extension(self, parent: Option<&Handle>, data: &[u8]) -> io::Result<(u64, Vec<u8>)> {
        if parent.is_some_and(|p| p.client.plugin != self.plugin) {
            return Err(invalid());
        }
        let mut cx = Context::default();
        let id = self.invoke(
            parent.map_or(0, |p| p.id),
            EXTENSION,
            data,
            &mut [],
            &mut cx,
        )?;
        Ok((id, cx.output))
    }

    pub fn create(self, parent: Option<&Handle>, request: impl Serialize) -> io::Result<Handle> {
        let data = Zeroizing::new(serde_json::to_vec(&request).map_err(|_| invalid())?);
        let (id, bytes) = self.extension(parent, &data)?;
        drop(Zeroizing::new(bytes));
        self.handle(id)
    }

    pub fn request<T: DeserializeOwned>(
        self,
        parent: Option<&Handle>,
        request: impl Serialize,
    ) -> io::Result<T> {
        let data = Zeroizing::new(serde_json::to_vec(&request).map_err(|_| invalid())?);
        let bytes = Zeroizing::new(self.exchange(parent, &data)?);
        serde_json::from_slice(&bytes).map_err(|_| invalid())
    }

    /// Opaque extension bytes. The caller must clear sensitive replies.
    pub fn exchange(self, parent: Option<&Handle>, bytes: &[u8]) -> io::Result<Vec<u8>> {
        let (id, bytes) = self.extension(parent, bytes)?;
        if id != 0 {
            drop(Zeroizing::new(bytes));
            drop(self.handle(id)?);
            return Err(invalid());
        }
        Ok(bytes)
    }

    pub fn handle(self, id: u64) -> io::Result<Handle> {
        if id == 0 {
            return Err(invalid());
        }
        Ok(Handle { client: self, id })
    }
}

/// A unique ownership token. This side never dereferences module data.
pub struct Handle {
    client: Client,
    id: u64,
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = self
            .client
            .invoke(self.id, RELEASE, &[], &mut [], &mut Context::default());
    }
}

impl Handle {
    fn run(&self, request: Request, cx: &mut Context<'_>) -> io::Result<u64> {
        let data =
            serde_json::to_vec(&request).map_err(|_| io::Error::from(ErrorKind::InvalidInput))?;
        self.client.invoke(self.id, FILE, &data, &mut [], cx)
    }
    fn with<T: DeserializeOwned>(&self, request: Request, mut cx: Context<'_>) -> io::Result<T> {
        self.run(request, &mut cx)?;
        serde_json::from_slice(&cx.output).map_err(|_| invalid())
    }
    fn call<T: DeserializeOwned>(&self, request: Request) -> io::Result<T> {
        self.with(request, Context::default())
    }
    fn reader(&self, request: Request) -> io::Result<Box<dyn Read + Send>> {
        let id = self.run(request, &mut Context::default())?;
        Ok(self.client.handle(id)?.into_reader())
    }
    pub fn into_reader(self) -> Box<dyn Read + Send> {
        Box::new(RemoteReader(self))
    }
    pub fn into_location(self) -> io::Result<Location> {
        let mut descriptor: Descriptor = self.call(Request::Describe)?;
        Ok(Location {
            path: std::mem::take(&mut descriptor.path),
            source: Arc::new(Remote(self, descriptor)),
        })
    }
}

/// Adopt a location previously returned by a provider-specific operation.
pub fn location(plugin: Plugin, id: u64) -> io::Result<Location> {
    Client::new(plugin)?.handle(id)?.into_location()
}

struct RemoteReader(Handle);
impl Read for RemoteReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self
            .0
            .client
            .invoke(self.0.id, READ, &[], buf, &mut Context::default())?;
        if n > buf.len() as u64 {
            return Err(invalid());
        }
        Ok(n as usize)
    }
}

struct Remote(Handle, Descriptor);

impl FileSource for Remote {
    fn is_remote(&self) -> bool {
        true
    }
    fn is_elevated(&self) -> bool {
        self.1.elevated
    }
    fn publication(&self) -> Publication {
        self.1.publication
    }
    fn can_recycle(&self) -> bool {
        self.1.recycle
    }
    fn virtual_directories(&self) -> bool {
        self.1.virtual_directories
    }
    fn versions(&self) -> Option<&dyn VersionStore> {
        self.1.versions.then_some(self)
    }
    fn transfer_endpoint(&self) -> Option<(&str, u16)> {
        self.1
            .endpoint
            .as_ref()
            .map(|(name, port)| (name.as_str(), *port))
    }
    fn resolve_uri(&self, uri: &str) -> Option<PathBuf> {
        self.0.call(Request::Resolve(uri.into())).ok().flatten()
    }
    fn storage_path(&self, p: &Path) -> PathBuf {
        self.0
            .call(Request::Storage(p.into()))
            .unwrap_or_else(|_| p.into())
    }
    fn display_path(&self, p: &Path) -> String {
        self.0
            .call(Request::Display(p.into()))
            .unwrap_or_else(|_| p.display().to_string())
    }
    fn transfer_name(&self, p: &Path) -> io::Result<OsString> {
        self.0
            .call::<String>(Request::Name(p.into()))
            .map(Into::into)
    }
    fn child(&self, p: &Path, name: &OsStr) -> io::Result<PathBuf> {
        self.0.call(Request::Child(
            p.into(),
            name.to_str().ok_or(ErrorKind::InvalidInput)?.into(),
        ))
    }
    fn list(&self, p: &Path) -> io::Result<Vec<Entry>> {
        self.0.call(Request::List(p.into()))
    }
    fn list_page(&self, p: &Path, token: Option<&str>) -> io::Result<Listing> {
        self.0.call(Request::Page(p.into(), token.map(Into::into)))
    }
    fn list_page_checked(
        &self,
        p: &Path,
        token: Option<&str>,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Listing> {
        if !self.1.checked_page {
            return self.list_page(p, token);
        }
        self.0.with(
            Request::CheckedPage(p.into(), token.map(Into::into)),
            Context {
                advance: Some(&mut |_| check()),
                ..Default::default()
            },
        )
    }
    fn finish_listing(&self, entries: &mut [Entry]) -> io::Result<()> {
        if self.virtual_directories() {
            let mut out: Vec<Entry> = self.0.call(Request::Finish(entries.to_vec()))?;
            if out.len() != entries.len() {
                return Err(invalid());
            }
            entries.swap_with_slice(&mut out);
        }
        Ok(())
    }
    fn list_tree(&self, p: &Path) -> io::Result<Vec<Entry>> {
        self.0.call(Request::Tree(p.into()))
    }
    fn parallel_tree_reads(&self) -> bool {
        self.0.client.plugin == Plugin::Sftp
    }
    fn probe_du(
        &self,
        root: &Path,
        check: &dyn Fn() -> io::Result<()>,
    ) -> ServerResult<FolderSummary> {
        if self.is_elevated() {
            return Ok(Err(ScanFailure::Elevated));
        }
        if !self.1.du_summary || !self.parallel_tree_reads() {
            return Ok(Err(ScanFailure::MissingPluginSupport));
        }
        if !self.1.scan_diagnostics {
            return Ok(self.du_summary(root, check)?.ok_or(ScanFailure::Unreported));
        }
        self.0.with(
            Request::ProbeDu(root.into()),
            Context {
                advance: Some(&mut |_| check()),
                ..Default::default()
            },
        )
    }

    fn probe_tree(
        &self,
        root: &Path,
        levels: Option<u32>,
        check: &dyn Fn() -> io::Result<()>,
        report: Option<&mut dyn FnMut(TreeUpdate)>,
    ) -> ServerResult<TreeListing> {
        if self.is_elevated() {
            return Ok(Err(ScanFailure::Elevated));
        }
        if !self.1.scan_diagnostics {
            if levels.is_some() {
                return Ok(Err(ScanFailure::MissingPluginSupport));
            }
            let listing = match report {
                Some(report) => self.flat_tree_observed(root, check, report)?,
                None => self.flat_tree(root, check)?,
            };
            return Ok(listing.ok_or(ScanFailure::Unreported));
        }
        let request = Request::ProbeTree(root.into(), levels, report.is_some());
        let mut advance = |_| check();
        let mut context = Context {
            advance: Some(&mut advance),
            ..Default::default()
        };
        if let Some(report) = report {
            context.tree = Some(report);
        }
        self.0.with(request, context)
    }

    fn probe_text(
        &self,
        root: &Path,
        paths: &[PathBuf],
        text: &str,
        case: bool,
        check: &dyn Fn() -> io::Result<()>,
    ) -> ServerResult<TextMatches> {
        if self.is_elevated() {
            return Ok(Err(ScanFailure::Elevated));
        }
        if !self.1.search_text {
            return Ok(Err(ScanFailure::MissingPluginSupport));
        }
        if !self.1.scan_diagnostics {
            return Ok(self
                .search_text(root, paths, text, case, check)?
                .ok_or(ScanFailure::Unreported));
        }
        self.0.with(
            Request::ProbeText(root.into(), paths.to_vec(), text.to_owned(), case),
            Context {
                advance: Some(&mut |_| check()),
                ..Default::default()
            },
        )
    }

    fn du_summary(
        &self,
        root: &Path,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Option<FolderSummary>> {
        if !self.1.du_summary || !self.parallel_tree_reads() || self.is_elevated() {
            return Ok(None);
        }
        self.0.with(
            Request::DuSummary(root.into()),
            Context {
                advance: Some(&mut |_| check()),
                ..Default::default()
            },
        )
    }
    fn flat_tree(
        &self,
        p: &Path,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Option<TreeListing>> {
        self.0.with(
            Request::Flat(p.into()),
            Context {
                advance: Some(&mut |_| check()),
                ..Default::default()
            },
        )
    }
    fn flat_tree_observed(
        &self,
        root: &Path,
        check: &dyn Fn() -> io::Result<()>,
        report: &mut dyn FnMut(TreeUpdate),
    ) -> io::Result<Option<TreeListing>> {
        if !self.1.tree_updates {
            return self.flat_tree(root, check);
        }
        self.0.with(
            Request::FlatObserved(root.into()),
            Context {
                advance: Some(&mut |_| check()),
                tree: Some(report),
                ..Default::default()
            },
        )
    }
    fn search_text(
        &self,
        root: &Path,
        paths: &[PathBuf],
        text: &str,
        case: bool,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Option<std::collections::HashMap<PathBuf, bool>>> {
        if !self.1.search_text {
            return Ok(None);
        }
        check()?;
        self.0.with(
            Request::SearchText(root.into(), paths.to_vec(), text.to_owned(), case),
            Context {
                advance: Some(&mut |_| check()),
                ..Default::default()
            },
        )
    }
    fn is_link(&self, p: &Path) -> io::Result<bool> {
        self.0.call(Request::Link(p.into()))
    }
    fn transfer_info(&self, p: &Path) -> io::Result<Option<Entry>> {
        self.0.call(Request::Info(p.into()))
    }
    fn transfer_id(&self, p: &Path) -> io::Result<Option<u128>> {
        self.0.call(Request::Identity(p.into()))
    }
    fn set_file_info(
        &self,
        p: &Path,
        info: &EntryMetadata,
        time: bool,
        attrs: bool,
    ) -> io::Result<()> {
        self.0.call(Request::SetInfo(p.into(), *info, time, attrs))
    }
    fn copy_new_checked(&self, from: &Path, to: &Path, id: Option<u128>) -> io::Result<bool> {
        self.0.call(Request::Copy(from.into(), to.into(), id))
    }
    fn copy_from_session(
        &self,
        source: &dyn FileSource,
        from: &Path,
        to: &Path,
        advance: &mut dyn FnMut(u64) -> io::Result<()>,
    ) -> io::Result<bool> {
        let Some(other) = (source as &dyn std::any::Any).downcast_ref::<Self>() else {
            return Ok(false);
        };
        if self.0.client.plugin != other.0.client.plugin {
            return Ok(false);
        }
        self.0.with(
            Request::SessionCopy(other.0.id, from.into(), to.into()),
            Context {
                advance: Some(advance),
                ..Default::default()
            },
        )
    }
    fn open(&self, p: &Path) -> io::Result<Box<dyn Read + Send>> {
        self.0.reader(Request::Open(p.into()))
    }
    fn preview(&self, p: &Path, limit: u64) -> io::Result<Box<dyn Read + Send>> {
        self.0.reader(Request::Preview(p.into(), limit))
    }
    fn open_checked(&self, p: &Path, id: Option<u128>) -> io::Result<Box<dyn Read + Send>> {
        self.0.reader(Request::OpenChecked(p.into(), id))
    }
    fn write_new(&self, p: &Path, input: &mut dyn Read) -> io::Result<()> {
        self.0.with(
            Request::Write(p.into()),
            Context {
                input: Some(input),
                ..Default::default()
            },
        )
    }
    fn publish(&self, p: &Path, id: Option<u128>, input: &mut dyn Read) -> io::Result<()> {
        self.0.with(
            Request::Publish(p.into(), id),
            Context {
                input: Some(input),
                ..Default::default()
            },
        )
    }
    fn create_dir(&self, p: &Path) -> io::Result<()> {
        self.0.call(Request::Mkdir(p.into()))
    }
    fn rename_new(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.0.call(Request::Rename(from.into(), to.into()))
    }
    fn replace_file(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.0.call(Request::Replace(from.into(), to.into()))
    }
    fn remove(&self, p: &Path, kind: Kind) -> io::Result<()> {
        self.0.call(Request::Remove(p.into(), kind))
    }
    fn remove_checked(&self, p: &Path, kind: Kind, id: Option<u128>) -> io::Result<()> {
        self.0.call(Request::RemoveChecked(p.into(), kind, id))
    }
    fn recycle(&self, p: &Path) -> io::Result<()> {
        self.0.call(Request::Recycle(p.into()))
    }
}

impl VersionStore for Remote {
    fn history(&self, p: &Path, cursor: Option<&str>) -> io::Result<History> {
        self.0
            .call(Request::History(p.into(), cursor.map(Into::into)))
    }
    fn read_revision(
        &self,
        p: &Path,
        selected: &Revision,
        limit: Option<u64>,
    ) -> io::Result<Box<dyn Read + Send>> {
        self.0
            .reader(Request::Revision(p.into(), selected.clone(), limit))
    }
    fn properties(&self, p: &Path, selected: &Revision) -> io::Result<Vec<(String, String)>> {
        self.0.call(Request::Properties(p.into(), selected.clone()))
    }
    fn tags(&self, p: &Path, selected: &Revision) -> io::Result<Vec<(String, String)>> {
        self.0.call(Request::Tags(p.into(), selected.clone()))
    }
    fn restore(&self, p: &Path, selected: &Revision, current: &Revision) -> io::Result<()> {
        self.0.call(Request::Restore(
            p.into(),
            selected.clone(),
            current.clone(),
        ))
    }
}

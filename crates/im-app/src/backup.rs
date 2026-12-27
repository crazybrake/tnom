//! Writes the archives of a profile into the folder of the person, in a
//! thread of its own: the worker and the sync go on.

use im_core::backup::{BackupKeys, Reader};
use im_core::client::{ArchiveJob, BackupProblem, BackupView, Client};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The age and the folder are checked at this interval.
const CHECK_EVERY: Duration = Duration::from_secs(3600);
/// How many own files of a key stay.
const KEPT: usize = 2;
/// A lock waits this long for the writer to remove its file.
const STOP_WAIT: Duration = Duration::from_secs(2);

/// Where an archive goes.
#[derive(Clone)]
struct Target {
    folder: PathBuf,
    keys: BackupKeys,
    /// The files that this device wrote there before, the oldest first.
    files: Vec<String>,
    /// The date in the name.
    day: String,
}

/// Writes an archive and gives the own files that are there now. The
/// file gets its name only when all of it was read back.
fn write_archive(
    job: ArchiveJob,
    target: &Target,
    stop: &AtomicBool,
) -> Result<Vec<String>, BackupProblem> {
    write_through(job, target, |file| Stoppable { file, stop })
}

/// `wrap` stands between the archive and its file.
fn write_through<W: Write>(
    job: ArchiveJob,
    target: &Target,
    wrap: impl FnOnce(File) -> W,
) -> Result<Vec<String>, BackupProblem> {
    if !target.folder.is_dir() {
        return Err(BackupProblem::NoFolder);
    }
    let name = free_name(target);
    let part =
        target.folder.join(format!(".{name}-{}.part", std::process::id()));
    let done = write_part(job, target, &part, wrap)
        .and_then(|()| Ok(fs::rename(&part, target.folder.join(&name))?));
    if let Err(error) = done {
        let _ = fs::remove_file(&part);
        return Err(problem_of(&error, &target.folder));
    }
    // the name is on the disk too; not each file system can do this
    if let Ok(folder) = File::open(&target.folder) {
        let _ = folder.sync_all();
    }
    Ok(keep_last(target, name))
}

fn write_part<W: Write>(
    job: ArchiveJob,
    target: &Target,
    part: &Path,
    wrap: impl FnOnce(File) -> W,
) -> anyhow::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(part)?;
    let on_disk = file.try_clone()?;
    let mut out = job.write(BufWriter::new(wrap(file)))?;
    out.flush()?;
    drop(out);
    on_disk.sync_all()?;
    let file = BufReader::new(File::open(part)?);
    let read = |error| anyhow::anyhow!("the file reads as {error:?}");
    for part in Reader::new(file, &target.keys).map_err(read)? {
        part.map_err(read)?;
    }
    Ok(())
}

fn problem_of(error: &anyhow::Error, folder: &Path) -> BackupProblem {
    let kind = error.downcast_ref::<io::Error>().map(io::Error::kind);
    match kind {
        _ if !folder.is_dir() => BackupProblem::NoFolder,
        Some(
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded,
        ) => BackupProblem::NoSpace,
        _ => BackupProblem::Failed,
    }
}

/// `tnom-DAY-KEYID.tnombackup`, with a number from the second file of a
/// day on.
fn free_name(target: &Target) -> String {
    let id: String =
        target.keys.id.iter().map(|byte| format!("{byte:02x}")).collect();
    let base = format!("tnom-{}-{id}", target.day);
    let mut name = format!("{base}.tnombackup");
    let mut number = 1;
    while target.folder.join(&name).exists() {
        number += 1;
        name = format!("{base}-{number}.tnombackup");
    }
    name
}

/// Removes the older own files. A file that does not go stays in the
/// list for the next time.
fn keep_last(target: &Target, name: String) -> Vec<String> {
    let mut files: Vec<String> = target
        .files
        .iter()
        .filter(|name| target.folder.join(name).exists())
        .cloned()
        .collect();
    files.push(name);
    let extra = files.len().saturating_sub(KEPT);
    let mut number = 0;
    files.retain(|name| {
        number += 1;
        number > extra
            || fs::remove_file(target.folder.join(name)).is_err()
    });
    files
}

/// A file that fails when the profile closes.
struct Stoppable<'a> {
    file: File,
    stop: &'a AtomicBool,
}

impl Write for Stoppable<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.stop.load(Relaxed) {
            return Err(io::Error::other("the profile closes"));
        }
        self.file.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

type Outcome = Result<Vec<String>, BackupProblem>;
type Writer =
    Arc<dyn Fn(ArchiveJob, &Target, &AtomicBool) -> Outcome + Send + Sync>;

/// One file that the person sends somewhere (iOS has no folder).
struct Shared {
    file: PathBuf,
    id: [u8; 8],
    made_at: u64,
}

struct Running {
    /// The file is for the person, not for the folder.
    share: bool,
    outcome: Receiver<Outcome>,
    stop: Arc<AtomicBool>,
    target: Target,
    made_at: u64,
}

/// The archives of the open profile: at most one is written at a time.
pub(crate) struct Backups {
    writer: Writer,
    running: Option<Running>,
    problem: Option<BackupProblem>,
    checked: Option<Instant>,
    /// Write one also when the last one is not old.
    asked: bool,
    shown: Option<BackupView>,
    /// The directory of a wanted file to send.
    share: Option<PathBuf>,
    shared: Option<Shared>,
    /// The news about that file for the screens.
    ready: Option<Result<PathBuf, BackupProblem>>,
}

impl Default for Backups {
    fn default() -> Self {
        Self::with_writer(Arc::new(write_archive))
    }
}

impl Backups {
    fn with_writer(writer: Writer) -> Self {
        Self {
            writer,
            running: None,
            problem: None,
            checked: None,
            asked: false,
            shown: None,
            share: None,
            shared: None,
            ready: None,
        }
    }

    /// Checks at the next step: the key or the folder changed.
    pub(crate) fn check_now(&mut self) {
        self.checked = None;
    }

    /// The person wants an archive now.
    pub(crate) fn write_now(&mut self) {
        self.asked = true;
        self.checked = None;
    }

    /// The person wants one file to send; it goes into `directory`.
    pub(crate) fn share(&mut self, directory: PathBuf) {
        self.drop_shared();
        self.share = Some(directory);
    }

    /// The file to send, or why there is none; one time.
    pub(crate) fn take_ready(
        &mut self,
    ) -> Option<Result<PathBuf, BackupProblem>> {
        self.ready.take()
    }

    /// The person sent the file, or did not: it goes in each case.
    pub(crate) fn sent(&mut self, client: &mut Client, sent: bool) {
        self.share = None;
        self.ready = None;
        // nobody waits for the file any more
        if self.running.as_ref().is_some_and(|running| running.share) {
            if let Some(running) = self.running.take() {
                running.stop.store(true, Relaxed);
            }
        }
        let Some(shared) = self.drop_shared() else {
            return;
        };
        if sent {
            let noted =
                client.archive_written(&shared.id, shared.made_at, None);
            if let Err(error) = noted {
                tracing::warn!(%error, "the archive could not be noted");
            }
        }
    }

    fn drop_shared(&mut self) -> Option<Shared> {
        let shared = self.shared.take()?;
        let _ = fs::remove_file(&shared.file);
        Some(shared)
    }

    fn start_share(
        &mut self,
        client: &Client,
        folder: PathBuf,
    ) -> anyhow::Result<()> {
        let Some(keys) = client.backup_keys()? else {
            anyhow::bail!("no recovery key");
        };
        self.write(client, folder, keys, Vec::new(), true)
    }

    #[cfg(test)]
    fn busy(&self) -> bool {
        self.running.is_some()
    }

    /// Takes the result of the writer, or starts it when an archive is
    /// due. True when the view can be different.
    pub(crate) fn step(&mut self, client: &mut Client) -> bool {
        if let Some(running) = &self.running {
            let outcome = match running.outcome.try_recv() {
                Ok(outcome) => outcome,
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => {
                    Err(BackupProblem::Failed)
                }
            };
            if let Some(running) = self.running.take() {
                self.finish(client, running, outcome);
            }
            return true;
        }
        if let Some(folder) = self.share.take() {
            if let Err(error) = self.start_share(client, folder) {
                tracing::warn!(%error, "the archive did not start");
                self.ready = Some(Err(BackupProblem::Failed));
            }
            return true;
        }
        if self.checked.is_some_and(|at| at.elapsed() < CHECK_EVERY) {
            return false;
        }
        self.checked = Some(Instant::now());
        if let Err(error) = self.start(client) {
            tracing::warn!(%error, "the archive did not start");
            self.problem = Some(BackupProblem::Failed);
        }
        true
    }

    fn start(&mut self, client: &Client) -> anyhow::Result<()> {
        let asked = std::mem::take(&mut self.asked);
        let view = client.backup_view()?;
        let (Some(folder), Some(keys)) =
            (view.folder, client.backup_keys()?)
        else {
            self.problem = None;
            return Ok(());
        };
        if !folder.is_dir() {
            self.problem = Some(BackupProblem::NoFolder);
            return Ok(());
        }
        if self.problem == Some(BackupProblem::NoFolder) {
            self.problem = None;
        }
        if !view.due && !asked {
            return Ok(());
        }
        let files = client.backup_files()?;
        self.write(client, folder, keys, files, false)
    }

    fn write(
        &mut self,
        client: &Client,
        folder: PathBuf,
        keys: BackupKeys,
        files: Vec<String>,
        share: bool,
    ) -> anyhow::Result<()> {
        let job = client.archive_job(keys.clone())?;
        let made_at = job.made_at();
        let target = Target {
            folder,
            keys,
            files,
            day: im_core::time::day(made_at),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let (sender, outcome) = sync_channel(1);
        let writer = self.writer.clone();
        let (to, stopped) = (target.clone(), stop.clone());
        std::thread::Builder::new().name("backup".into()).spawn(
            move || {
                let _ = sender.send(writer(job, &to, &stopped));
            },
        )?;
        self.running =
            Some(Running { share, outcome, stop, target, made_at });
        Ok(())
    }

    fn finish(
        &mut self,
        client: &mut Client,
        running: Running,
        outcome: Outcome,
    ) {
        if running.share {
            let Running { target, made_at, .. } = running;
            self.ready = Some(outcome.map(|files| {
                let name = files.last().map_or("", String::as_str);
                let file = target.folder.join(name);
                let id = target.keys.id;
                self.shared =
                    Some(Shared { file: file.clone(), id, made_at });
                file
            }));
            return;
        }
        let files = match outcome {
            Ok(files) => files,
            Err(problem) => {
                tracing::warn!(?problem, "no archive was written");
                self.problem = Some(problem);
                return;
            }
        };
        self.problem = None;
        let Running { target, made_at, .. } = running;
        let folder = client.backup_view().ok().and_then(|v| v.folder);
        // the person chose another folder in the meantime
        if folder.as_ref() != Some(&target.folder) {
            self.checked = None;
            return;
        }
        let id = &target.keys.id;
        if let Err(error) =
            client.archive_written(id, made_at, Some(files))
        {
            tracing::warn!(%error, "the archive could not be noted");
            self.problem = Some(BackupProblem::Failed);
        }
    }

    pub(crate) fn view(
        &self,
        client: &Client,
    ) -> anyhow::Result<BackupView> {
        Ok(BackupView { problem: self.problem, ..client.backup_view()? })
    }

    /// The view, if the screens do not have it yet.
    pub(crate) fn news(&mut self, client: &Client) -> Option<BackupView> {
        let view = self.view(client).ok()?;
        if self.shown.as_ref() == Some(&view) {
            return None;
        }
        self.shown = Some(view.clone());
        Some(view)
    }

    /// The profile closes: the writer ends and removes its file.
    pub(crate) fn stop(&mut self) {
        if let Some(running) = self.running.take() {
            running.stop.store(true, Relaxed);
            let _ = running.outcome.recv_timeout(STOP_WAIT);
        }
        self.drop_shared();
        *self = Self::with_writer(self.writer.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::tests::pair;
    use im_core::backup::RecoveryKey;
    use std::sync::mpsc::channel;

    const DAY: &str = "2026-12-26";

    /// A client with a chat, its key, and an empty folder.
    struct Stand {
        _root: tempfile::TempDir,
        alice: Client,
        bob: Client,
        folder: tempfile::TempDir,
    }

    impl Stand {
        fn new() -> Self {
            let (root, mut alice, bob, _) = pair();
            alice
                .set_recovery_key(&RecoveryKey::generate().unwrap())
                .unwrap();
            let folder = tempfile::tempdir().unwrap();
            alice.set_backup_folder(folder.path()).unwrap();
            Self { _root: root, alice, bob, folder }
        }

        fn target(&self, files: &[String]) -> Target {
            Target {
                folder: self.folder.path().to_owned(),
                keys: self.alice.backup_keys().unwrap().unwrap(),
                files: files.to_vec(),
                day: DAY.to_owned(),
            }
        }

        fn job(&self) -> ArchiveJob {
            let keys = self.alice.backup_keys().unwrap().unwrap();
            self.alice.archive_job(keys).unwrap()
        }

        fn write(
            &self,
            files: &[String],
        ) -> Result<Vec<String>, BackupProblem> {
            let go = AtomicBool::new(false);
            write_archive(self.job(), &self.target(files), &go)
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(self.folder.path())
                .unwrap()
                .map(|one| one.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }

    /// A disk that fails after some bytes.
    struct Full(File, usize);

    impl Write for Full {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.1 == 0 {
                return Err(io::ErrorKind::StorageFull.into());
            }
            let count = bytes.len().min(self.1);
            self.1 -= count;
            self.0.write(&bytes[..count])
        }

        fn flush(&mut self) -> io::Result<()> {
            self.0.flush()
        }
    }

    #[test]
    fn the_file_has_the_day_and_the_key_and_opens() {
        let stand = Stand::new();
        let files = stand.write(&[]).unwrap();
        let keys = stand.alice.backup_keys().unwrap().unwrap();
        let id: String =
            keys.id.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(files, [format!("tnom-{DAY}-{id}.tnombackup")]);
        assert_eq!(stand.names(), files);
        let file =
            File::open(stand.folder.path().join(&files[0])).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = file.metadata().unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let parts = Reader::new(file, &keys).unwrap();
        assert!(parts.map(Result::unwrap).count() >= 2);
    }

    #[test]
    fn a_cancelled_share_does_not_count_as_a_backup() {
        let mut stand = Stand::new();
        let directory = tempfile::tempdir().unwrap();
        // the folder has nothing to do at this time
        let mut backups = Backups {
            checked: Some(Instant::now()),
            ..Backups::default()
        };
        for sent in [false, true] {
            backups.share(directory.path().to_owned());
            let file = loop {
                backups.step(&mut stand.alice);
                if let Some(ready) = backups.take_ready() {
                    break ready.unwrap();
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            assert!(file.is_file());
            backups.sent(&mut stand.alice, sent);
            assert!(!file.exists());
            let view = stand.alice.backup_view().unwrap();
            assert_eq!(view.last.is_some(), sent);
            assert!(view.written.is_none() || sent);
        }
        assert_eq!(stand.names(), Vec::<String>::new());
    }

    #[test]
    fn a_failed_write_keeps_the_last_file() {
        let stand = Stand::new();
        let files = stand.write(&[]).unwrap();
        let path = stand.folder.path().join(&files[0]);
        let before = fs::read(&path).unwrap();
        for room in [0, 20, 200] {
            let result = write_through(
                stand.job(),
                &stand.target(&files),
                |file| Full(file, room),
            );
            assert_eq!(result, Err(BackupProblem::NoSpace));
            assert_eq!(stand.names(), files);
            assert_eq!(fs::read(&path).unwrap(), before);
        }
    }

    #[test]
    fn a_disk_that_loses_bytes_is_found() {
        /// It says that it wrote all bytes.
        struct Lying(File, usize);
        impl Write for Lying {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                let count = bytes.len().min(self.1);
                self.1 -= count;
                self.0.write_all(&bytes[..count])?;
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let stand = Stand::new();
        let target = stand.target(&[]);
        let result =
            write_through(stand.job(), &target, |file| Lying(file, 200));
        assert_eq!(result, Err(BackupProblem::Failed));
        assert!(stand.names().is_empty());
    }

    #[test]
    fn two_files_stay_and_foreign_files_too() {
        let stand = Stand::new();
        let foreign = [
            "tnom-2026-01-01-0011223344556677.tnombackup",
            "tnom-notes.tnombackup",
        ];
        for name in foreign {
            fs::write(stand.folder.path().join(name), "x").unwrap();
        }
        let mut files = Vec::new();
        let mut first = String::new();
        for round in 0..3 {
            files = stand.write(&files).unwrap();
            if round == 0 {
                first.clone_from(&files[0]);
            }
        }
        assert_eq!(files.len(), 2);
        assert!(!files.contains(&first));
        assert!(files[1].ends_with("-3.tnombackup"), "{files:?}");
        let mut wanted = files.clone();
        wanted.extend(foreign.map(str::to_owned));
        wanted.sort();
        assert_eq!(stand.names(), wanted);
    }

    #[test]
    fn a_missing_folder_is_not_made() {
        let stand = Stand::new();
        let mut target = stand.target(&[]);
        target.folder = stand.folder.path().join("away");
        let go = AtomicBool::new(false);
        let result = write_archive(stand.job(), &target, &go);
        assert_eq!(result, Err(BackupProblem::NoFolder));
        assert!(!target.folder.exists());
    }

    #[test]
    fn a_stop_leaves_no_file() {
        let stand = Stand::new();
        let stop = AtomicBool::new(true);
        let result = write_archive(stand.job(), &stand.target(&[]), &stop);
        assert!(result.is_err());
        assert!(stand.names().is_empty());
    }

    /// Steps until the writer is ready.
    fn finish(backups: &mut Backups, client: &mut Client) {
        for _ in 0..500 {
            backups.step(client);
            if !backups.busy() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the archive did not end");
    }

    #[test]
    fn a_new_key_writes_a_new_archive_at_once() {
        let mut stand = Stand::new();
        let mut backups = Backups::default();
        finish(&mut backups, &mut stand.alice);
        assert_eq!(stand.names().len(), 1);
        finish(&mut backups, &mut stand.alice);
        assert_eq!(stand.names().len(), 1, "it is not due again");
        let key = RecoveryKey::generate().unwrap();
        stand.alice.set_recovery_key(&key).unwrap();
        backups.check_now();
        finish(&mut backups, &mut stand.alice);
        // the file of the old key stays; its words still open it
        assert_eq!(stand.names().len(), 2);
        assert_eq!(stand.alice.backup_files().unwrap().len(), 1);
    }

    #[test]
    fn a_folder_that_is_away_is_a_problem_until_it_is_back() {
        let mut stand = Stand::new();
        let away = stand.folder.path().join("disk");
        stand.alice.set_backup_folder(&away).unwrap();
        let mut backups = Backups::default();
        finish(&mut backups, &mut stand.alice);
        let problem = |backups: &Backups, client: &Client| {
            backups.view(client).unwrap().problem
        };
        let no_folder = Some(BackupProblem::NoFolder);
        assert_eq!(problem(&backups, &stand.alice), no_folder);
        fs::create_dir(&away).unwrap();
        backups.check_now();
        finish(&mut backups, &mut stand.alice);
        assert_eq!(problem(&backups, &stand.alice), None);
        assert_eq!(fs::read_dir(&away).unwrap().count(), 1);
    }

    #[test]
    fn a_sync_goes_on_while_an_archive_is_written() {
        let mut stand = Stand::new();
        let (release, wait) = channel::<()>();
        let wait = std::sync::Mutex::new(wait);
        let mut backups =
            Backups::with_writer(Arc::new(move |job, target, stop| {
                wait.lock().unwrap().recv().unwrap();
                write_archive(job, target, stop)
            }));
        backups.step(&mut stand.alice);
        assert!(backups.busy());
        let chat = stand.alice.snapshot().unwrap().chats[0].id.clone();
        stand.alice.send(chat, "while it writes").unwrap();
        stand.alice.sync().unwrap();
        stand.bob.sync().unwrap();
        let chats = stand.bob.snapshot().unwrap().chats;
        let last = chats[0].messages.last().unwrap();
        assert_eq!(last.text, "while it writes");
        assert!(backups.busy() && stand.names().is_empty());
        release.send(()).unwrap();
        finish(&mut backups, &mut stand.alice);
        assert_eq!(stand.names().len(), 1);
        assert!(!stand.alice.backup_view().unwrap().due);
    }

    #[test]
    fn a_stop_ends_the_writer() {
        let mut stand = Stand::new();
        let (ended, wait) = channel();
        let mut backups =
            Backups::with_writer(Arc::new(move |_, _, stop| {
                while !stop.load(Relaxed) {
                    std::thread::yield_now();
                }
                ended.send(()).unwrap();
                Err(BackupProblem::Failed)
            }));
        backups.step(&mut stand.alice);
        backups.stop();
        wait.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(!backups.busy());
    }
}

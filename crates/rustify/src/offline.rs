use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct ActiveDownload {
    pub uri: String,
    pub title: String,
    pub done: usize,
    pub total: usize,
    pub canceling: bool,
    pub cancel: Arc<AtomicBool>,
}

impl Desk {
    pub fn is_downloaded(&self, uri: &str) -> bool {
        self.downloads.get(uri).is_some()
    }

    pub fn start_download(&mut self, ctx: &mut Context, uri: &str) {
        let uri = canonical_uri(uri);
        if !uri.starts_with("spotify:playlist:") && uri != LIKED {
            return;
        }
        if self.is_downloaded(&uri) {
            return;
        }
        if self.download.is_some() {
            ctx.toast(Some(Icon::Info), tr("A download is already in progress."));
            return;
        }
        let snapshot = match self.pages.get(&Route::item(&uri)).map(AsRef::as_ref) {
            Some(Page::List(l)) => Some(OfflinePlaylist::from(l)),
            _ => None,
        };
        let title = snapshot.as_ref().map(|p| p.title.clone()).unwrap_or_default();
        let cancel = Arc::new(AtomicBool::new(false));
        self.download = Some(ActiveDownload {
            uri: uri.clone(),
            title: title.clone(),
            done: 0,
            total: 0,
            canceling: false,
            cancel: cancel.clone(),
        });
        self.jobs.download_playlist(uri, snapshot, cancel);
        let msg = if title.is_empty() {
            tr("Downloading…").to_string()
        } else {
            tf("Downloading {name}", &[("name", &title)])
        };
        ctx.toast(Some(Icon::Download), &msg);
        ctx.request_repaint();
    }

    pub fn cancel_download(&mut self, ctx: &mut Context, uri: &str) {
        let uri = canonical_uri(uri);
        let Some(job) = self.download.as_mut().filter(|d| d.uri == uri) else {
            return;
        };
        if !job.canceling {
            job.canceling = true;
            job.cancel.store(true, Ordering::Relaxed);
            ctx.request_repaint();
        }
    }

    pub fn remove_download(&mut self, ctx: &mut Context, uri: &str) {
        if self.download.is_some() {
            ctx.toast(Some(Icon::Info), tr("A download is already in progress."));
            return;
        }
        let cache = AudioCache::default_dir();
        let uri = canonical_uri(uri);
        if self
            .downloads
            .remove_playlist_and_unpin(&uri, &cache)
            .is_some()
        {
            let _ = self.downloads.save_default();
            ctx.toast(Some(Icon::Trash), tr("Download removed"));
            ctx.request_repaint();
        }
    }

    pub fn download_progress(
        &mut self,
        ctx: &mut Context,
        uri: &str,
        title: &str,
        done: usize,
        total: usize,
    ) {
        if let Some(job) = self.download.as_mut().filter(|d| d.uri == uri) {
            if !title.is_empty() {
                job.title = title.to_string();
            }
            job.done = done;
            job.total = total;
            ctx.request_repaint();
        }
    }

    pub fn download_done(&mut self, ctx: &mut Context, uri: &str, outcome: DownloadOutcome) {
        if self.download.as_ref().is_some_and(|d| d.uri == uri) {
            self.download = None;
        }
        match outcome {
            DownloadOutcome::Done(playlist) => {
                let name = if playlist.title.is_empty() {
                    playlist.uri.clone()
                } else {
                    playlist.title.clone()
                };
                let mut next = self.downloads.clone();
                next.insert(*playlist);
                match next.save_default() {
                    Ok(()) => {
                        self.downloads = next;
                        let msg = tf("Downloaded {name}", &[("name", &name)]);
                        ctx.toast(Some(Icon::Check), &msg);
                    }
                    Err(_) => {
                        let cache = AudioCache::default_dir();
                        self.downloads.cleanup_orphans(&cache);
                        ctx.toast(Some(Icon::Warning), tr("Couldn't save the download."));
                    }
                }
            }
            DownloadOutcome::Cancelled => {
                ctx.toast(Some(Icon::Info), tr("Download canceled"));
            }
            DownloadOutcome::Failed(message) => {
                ctx.toast(Some(Icon::Warning), &message);
            }
        }
        ctx.request_repaint();
    }
}

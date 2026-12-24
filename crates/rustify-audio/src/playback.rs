use crate::eq::{EqRuntime, EqShared, EQ_BANDS};
use crate::mix::{Blend, Blender, Tempo};
#[cfg(target_os = "linux")]
use crate::pulse;
use crate::StreamDecoder;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
#[cfg(target_os = "linux")]
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const FADE_SECS: f32 = 0.12;

/// On Windows cpal starts the output thread at normal priority unless its `realtime` feature is
/// on. Register it with MMCSS so heavy CPU or disk load cannot starve the callback.
#[cfg(target_os = "windows")]
mod mmcss {
    use std::ffi::c_void;

    #[link(name = "avrt")]
    extern "system" {
        fn AvSetMmThreadCharacteristicsW(task_name: *const u16, task_index: *mut u32) -> *mut c_void;
        fn AvSetMmThreadPriority(handle: *mut c_void, priority: i32) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThread() -> *mut c_void;
        fn SetThreadPriority(thread: *mut c_void, priority: i32) -> i32;
    }

    const PRO_AUDIO: [u16; 10] = [
        b'P' as u16, b'r' as u16, b'o' as u16, b' ' as u16, b'A' as u16,
        b'u' as u16, b'd' as u16, b'i' as u16, b'o' as u16, 0,
    ];
    const AUDIO: [u16; 6] = [b'A' as u16, b'u' as u16, b'd' as u16, b'i' as u16, b'o' as u16, 0];

    fn register(task: &[u16]) -> *mut c_void {
        let mut index = 0u32;
        unsafe { AvSetMmThreadCharacteristicsW(task.as_ptr(), &mut index) }
    }

    /// Callback-thread MMCSS registration. "Pro Audio" puts the callback in the
    /// High scheduling category above foreground games; "Audio" is the fallback.
    pub struct Boost {
        handle: *mut c_void,
        attempts: u32,
    }
    // The handle is only touched on the callback thread owning this Boost.
    unsafe impl Send for Boost {}

    impl Boost {
        pub fn new() -> Self {
            Self { handle: std::ptr::null_mut(), attempts: 0 }
        }

        pub fn ensure(&mut self) {
            if !self.handle.is_null() || self.attempts >= 64 {
                return;
            }
            self.attempts += 1;
            let mut handle = register(&PRO_AUDIO);
            if handle.is_null() {
                handle = register(&AUDIO);
            }
            if !handle.is_null() {
                self.handle = handle;
                // AVRT_PRIORITY_CRITICAL keeps the callback above ordinary work.
                unsafe { AvSetMmThreadPriority(handle, 2); }
            }
        }
    }

    /// Decode/resample worker: keep it ahead of ordinary background load. Its
    /// MMCSS registration lasts for the worker thread's lifetime.
    pub fn boost_stream_worker() {
        let handle = register(&AUDIO);
        if handle.is_null() {
            unsafe { SetThreadPriority(GetCurrentThread(), 2); } // THREAD_PRIORITY_HIGHEST
        } else {
            unsafe { AvSetMmThreadPriority(handle, 2); }
        }
    }
}

/// Hides a cut in the sound, as after a seek or when the decoder was late: what was heard last dies
/// away while the rest fades in from silence. A jump between the two would click.
struct Splice {
    last: Vec<f32>,
    rest: Vec<f32>,
    decay: f32,
}
impl Splice {
    fn new(channels: usize, rate: u32) -> Self {
        let silence = vec![0.; channels];
        let decay = (-1. / (0.004 * rate.max(1) as f32)).exp();
        Self { last: silence.clone(), rest: silence, decay }
    }
    fn cut(&mut self) {
        self.rest.copy_from_slice(&self.last)
    }
    fn frame(&mut self, frame: &mut [f32]) {
        for ((x, rest), last) in frame.iter_mut().zip(&mut self.rest).zip(&mut self.last) {
            *x += *rest;
            *rest *= self.decay;
            *last = *x
        }
    }
    /// Nothing to play, so only what still dies away.
    fn silence(&mut self, output: &mut [f32]) {
        output.fill(0.);
        output.chunks_exact_mut(self.last.len()).for_each(|frame| self.frame(frame))
    }
}

pub struct Player {
    inner: PlayerInner,
    lost: Arc<AtomicBool>,
}

enum PlayerInner {
    Full(FullInner),
    Stream(StreamInner),
}

struct FullInner {
    stream: Stream,
    out_rate: u32,
    src_frames: u64,
    src_rate: u32,
    position: Arc<AtomicU64>,
    playing: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    volume: Arc<AtomicU32>,
    gain: Arc<AtomicU32>,
    eq: Arc<EqShared>,
}

/// Fixed-capacity ring for decoded samples. Reading never shifts the rest of
/// the queue, keeping the audio callback O(chunk) and allocation-free.
struct SampleRing {
    data: Vec<f32>,
    head: usize,
    len: usize,
}
impl SampleRing {
    fn with_capacity(capacity: usize) -> Self {
        Self {
            data: vec![0.; capacity.max(1)],
            head: 0,
            len: 0,
        }
    }
    fn len(&self) -> usize {
        self.len
    }
    fn is_empty(&self) -> bool {
        self.len == 0
    }
    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }
    fn push(&mut self, samples: &[f32]) {
        let cap = self.data.len();
        let n = samples.len().min(cap - self.len);
        if n == 0 {
            return;
        }
        let start = (self.head + self.len) % cap;
        let first = (cap - start).min(n);
        self.data[start..start + first].copy_from_slice(&samples[..first]);
        let rest = n - first;
        if rest > 0 {
            self.data[..rest].copy_from_slice(&samples[first..first + rest]);
        }
        self.len += n;
    }
    fn take(&mut self, out: &mut [f32]) -> usize {
        let cap = self.data.len();
        let n = out.len().min(self.len);
        if n == 0 {
            return 0;
        }
        let first = (cap - self.head).min(n);
        out[..first].copy_from_slice(&self.data[self.head..self.head + first]);
        let rest = n - first;
        if rest > 0 {
            out[first..first + rest].copy_from_slice(&self.data[..rest]);
        }
        self.head = (self.head + n) % cap;
        self.len -= n;
        n
    }
}

struct StreamQueue {
    samples: SampleRing,
    eof: bool,
    error: Option<String>,
    generation: u64,
    tempo: Tempo,
    /// Frames since `tempo` began.
    played: u64,
    stop: bool,
}
impl StreamQueue {
    /// The decoder has to catch up. At the end of a song there is nothing to wait for.
    fn is_late(&self) -> bool {
        self.samples.is_empty() && !self.eof
    }
    /// Enough is there to start a blend.
    fn is_ready(&self) -> bool {
        self.error.is_none()
            && (self.samples.len() >= self.samples.data.len() / 4 || self.eof && !self.samples.is_empty())
    }
}

/// A song on its way to the output. Its decoder thread is the last to let go of it, so the callback
/// never has to free one.
struct Song {
    queue: Mutex<StreamQueue>,
    wake: Condvar,
    duration_ms: u64,
}
impl Song {
    /// Two seconds of room.
    fn new(rate: u32, channels: usize, duration_ms: u64) -> Self {
        Self {
            queue: Mutex::new(StreamQueue {
                samples: SampleRing::with_capacity((rate as usize * 2).max(1) * channels),
                eof: false,
                error: None,
                generation: 0,
                tempo: Tempo::normal(0),
                played: 0,
                stop: false,
            }),
            wake: Condvar::new(),
            duration_ms,
        }
    }
    fn take(&self, q: &mut StreamQueue, out: &mut [f32], channels: usize) -> usize {
        let low = q.samples.data.len() * 3 / 4;
        let before = q.samples.len();
        let count = q.samples.take(out);
        q.played += (count / channels) as u64;
        if before > low && q.samples.len() <= low {
            self.wake.notify_one();
        }
        count
    }
    fn stop(&self) {
        if let Ok(mut q) = self.queue.lock() {
            q.stop = true;
            self.wake.notify_one();
        }
    }
}

/// The song that is mixed in next. Counted in frames of the output.
struct Next {
    song: Arc<Song>,
    blend: Blend,
    leave: u64,
    length: u64,
    /// Frames of the blend that were played. 0 while it has not begun.
    at: u64,
}

/// What the callback plays.
struct Mix {
    channels: usize,
    song: Arc<Song>,
    next: Option<Next>,
    /// Counts the times the middle of a blend was reached.
    handovers: u64,
    /// Counts the seeks.
    cuts: u64,
}
impl Mix {
    fn new(song: Arc<Song>, channels: usize) -> Self {
        Self { channels, song, next: None, handovers: 0, cuts: 0 }
    }
    fn is_mixing(&self) -> bool {
        self.next.as_ref().is_some_and(|next| next.at > 0)
    }
    /// The song a listener would name: the incoming one from the middle of a blend on.
    fn shown(&self) -> &Arc<Song> {
        match &self.next {
            Some(next) if next.at >= next.length / 2 => &next.song,
            _ => &self.song,
        }
    }
    fn position(&self) -> u64 {
        self.shown().queue.lock().map_or(0, |q| q.tempo.position(q.played) as u64)
    }
    fn is_over(&self) -> bool {
        !self.is_mixing() && self.song.queue.lock().is_ok_and(|q| q.eof && q.samples.is_empty())
    }
    /// Writes what comes next. Returns less than asked when a decoder is late or the music is over.
    fn fill(&mut self, out: &mut [f32], blender: &mut Blender) -> usize {
        let channels = self.channels;
        let mut done = 0;
        while done < out.len() {
            let out = &mut out[done..];
            let mut count = out.len();
            let Ok(mut q) = self.song.queue.lock() else { break };
            if let Some(next) = &mut self.next {
                let Ok(mut n) = next.song.queue.lock() else { break };
                let past = q.tempo.position(q.played) - next.leave as f64;
                // After a seek to somewhere behind it, the chance is gone.
                if next.at > 0 || (0. ..2.).contains(&past) && n.is_ready() {
                    if next.at == 0 {
                        blender.begin();
                    }
                    let before = next.at;
                    for frame in out.chunks_exact_mut(channels).take((next.length - before) as usize) {
                        // One that waits alone would lose the beat of the other.
                        if q.is_late() || n.is_late() {
                            break;
                        }
                        if self.song.take(&mut q, &mut blender.from, channels) == 0 {
                            blender.die_away(true);
                        }
                        if next.song.take(&mut n, &mut blender.to, channels) == 0 {
                            blender.die_away(false);
                        }
                        blender.mix(&next.blend, next.at, next.length, frame);
                        next.at += 1;
                    }
                    let middle = next.length / 2;
                    self.handovers += (before < middle && next.at >= middle) as u64;
                    done += (next.at - before) as usize * channels;
                    if next.at == before {
                        break;
                    }
                    if next.at == next.length {
                        drop((q, n));
                        let song = self.next.take().map(|next| next.song);
                        if let Some(song) = song {
                            std::mem::replace(&mut self.song, song).stop();
                        }
                    }
                    continue;
                }
                if past < 0. {
                    count = q.tempo.frames_until(q.played, next.leave as f64, count / channels) * channels;
                }
            }
            let got = self.song.take(&mut q, &mut out[..count], channels);
            if got == 0 {
                break;
            }
            done += got;
        }
        done
    }
    /// Goes on with the shown song at another place. That ends a blend, and one to come stays.
    fn seek(&mut self, target: u64) -> Result<(), String> {
        self.cuts += 1;
        if let Some(next) = self.next.take_if(|next| next.at > 0) {
            if next.at >= next.length / 2 {
                std::mem::replace(&mut self.song, next.song).stop();
            } else {
                next.song.stop();
            }
        }
        let mut q = self.song.queue.lock().map_err(|_| "audio queue unavailable")?;
        q.samples.clear();
        q.tempo = Tempo::normal(target);
        q.played = 0;
        q.eof = false;
        q.error = None;
        q.generation = q.generation.wrapping_add(1);
        self.song.wake.notify_one();
        Ok(())
    }
}

struct StreamShared {
    mix: Mutex<Mix>,
    position_out: AtomicU64,
    handovers: AtomicU64,
    mixing: AtomicBool,
    playing: AtomicBool,
    finished: AtomicBool,
    volume: AtomicU32,
    gain: AtomicU32,
    eq: Arc<EqShared>,
}

struct StreamInner {
    stream: Stream,
    shared: Arc<StreamShared>,
    out_rate: u32,
    seen_handovers: AtomicU64,
}

impl Drop for StreamInner {
    fn drop(&mut self) {
        if let Ok(mix) = self.shared.mix.lock() {
            mix.song.stop();
            if let Some(next) = &mix.next {
                next.song.stop();
            }
        }
    }
}

fn run_stream_producer(
    mut reader: StreamDecoder,
    song: Arc<Song>,
    out_rate: u32,
    out_channels: u16,
) {
    #[cfg(all(target_os = "windows", not(test)))]
    mmcss::boost_stream_worker();
    let src_rate = reader.rate as u64;
    let src_ch = reader.channels;
    let dst_ch = out_channels as usize;
    let dst_rate = out_rate as u64;
    // Two seconds absorb CPU/disk stalls; refill in short slices so the queue
    // lock is never held across a large copy.
    let limit = (out_rate as usize * 2).max(1) * dst_ch;
    let max_chunk = (out_rate as usize / 10).max(1) * dst_ch;
    // Fractions of a source frame are counted this finely, so the speed can change a little at a time.
    let one = dst_rate << 16;
    let mut generation = 0;
    let mut tempo = Tempo::normal(0);
    let mut made = 0;
    let mut phase = 0;
    let mut buf = Vec::new();
    let mut chunk = Vec::with_capacity(max_chunk);
    let mut packet = Ok(true);
    loop {
        let mut q = song.queue.lock().unwrap();
        while !q.stop && generation == q.generation && (q.samples.len() >= limit || q.eof) {
            q = song.wake.wait(q).unwrap();
        }
        if q.stop {
            break;
        }
        let current = q.generation;
        let wanted = q.tempo;
        let space = (limit - q.samples.len()).min(max_chunk);
        drop(q);
        if current != generation {
            generation = current;
            tempo = wanted;
            made = 0;
            buf.clear();
            phase = 0;
            packet = reader.seek(tempo.from.saturating_mul(src_rate) / dst_rate);
        }
        // Carry the last source frame and fractional phase across packet boundaries.
        // Decode and resample outside the callback's queue lock.
        if matches!(packet, Ok(true)) && phase / one + 1 >= (buf.len() / src_ch) as u64 {
            buf.extend_from_slice(reader.samples());
            packet = reader.advance();
        }
        let ready = matches!(packet, Ok(true));
        chunk.clear();
        let frames = buf.len() / src_ch;
        while chunk.len() < space {
            let i = (phase / one) as usize;
            if i >= frames || (ready && i + 1 == frames) {
                break;
            }
            let frac = (phase % one) as f32 / one as f32;
            for c in 0..dst_ch {
                let sc = c % src_ch;
                let a = buf[i * src_ch + sc];
                let b = buf[(i + 1).min(frames - 1) * src_ch + sc];
                chunk.push(a + (b - a) * frac);
            }
            phase += ((src_rate << 16) as f64 * tempo.speed(made)) as u64;
            made += 1;
        }
        let used = (phase / one).min(frames as u64);
        phase -= used * one;
        buf.drain(..used as usize * src_ch);
        let mut q = song.queue.lock().unwrap();
        if generation == q.generation {
            q.samples.push(&chunk);
            if !ready && buf.is_empty() {
                // Stay asleep at EOF so repeat-one can seek back to the start.
                q.error = packet.as_ref().err().cloned();
                q.eof = true;
            }
        }
    }
    drop(reader);
    while Arc::strong_count(&song) > 1 {
        thread::sleep(Duration::from_millis(10));
    }
}

/// Errors after which the callback is never run again. The others (a short
/// underrun, an automatic reroute, no realtime priority) leave the stream alive.
fn ends_stream(kind: cpal::ErrorKind) -> bool {
    use cpal::ErrorKind::*;
    matches!(
        kind,
        DeviceNotAvailable | StreamInvalidated | HostUnavailable
    )
}

fn on_stream_error(lost: &Arc<AtomicBool>) -> impl FnMut(cpal::Error) + Send + 'static {
    let lost = lost.clone();
    move |err| {
        eprintln!("audio stream error: {err}");
        if ends_stream(err.kind()) {
            lost.store(true, Ordering::Relaxed);
        }
    }
}

/// Whether this is a test, or the lab on made-up data. Neither may be heard, or disturb what is playing.
#[cfg(any(test, feature = "lab"))]
fn silent() -> bool {
    cfg!(test) || std::env::var_os("RUSTIFY_FIXTURE").is_some()
}

/// Something that can take the sound.
enum Output {
    #[cfg(any(test, feature = "lab"))]
    Silent,
    #[cfg(target_os = "linux")]
    Server(pulseaudio::Client, Option<String>),
    Device(cpal::Device, cpal::StreamConfig),
}

/// Keeps an output playing until it is dropped.
enum Stream {
    #[cfg(any(test, feature = "lab"))]
    Silent { _stream: Arc<()> },
    #[cfg(target_os = "linux")]
    Server(pulse::Stream),
    Device {
        _stream: cpal::Stream,
        _device: cpal::Device,
    },
}

// Only a sound server resamples for us and wants to know what plays.
#[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
impl Output {
    fn find(id: Option<&str>) -> Result<Self, String> {
        #[cfg(any(test, feature = "lab"))]
        if silent() {
            return Ok(Self::Silent);
        }
        #[cfg(target_os = "linux")]
        if id.is_none_or(|id| id.starts_with(pulse::SCHEME)) {
            if let Some(server) = pulse::connect() {
                let sink = id.and_then(|id| id.strip_prefix(pulse::SCHEME));
                return Ok(Self::Server(server, sink.map(str::to_owned)));
            }
        }
        let host = cpal::default_host();
        // A chosen device that is unplugged must not leave the player silent.
        let device = id
            .and_then(|raw| raw.parse().ok())
            .and_then(|id| host.device_by_id(&id))
            .or_else(|| host.default_output_device())
            .ok_or("audio output device unavailable")?;
        let mut config = device
            .default_output_config()
            .map_err(|e| format!("default output config: {e}"))?
            .config();
        #[cfg(target_os = "windows")]
        {
            // Shared-mode WASAPI otherwise queues only one device period (~10 ms). Extra
            // slack keeps late callbacks from reaching the speakers while the PC is busy.
            config.buffer_size = cpal::BufferSize::Fixed(((config.sample_rate as u64 * 80 / 1000) as u32).max(1));
        }
        Ok(Self::Device(device, config))
    }

    /// Sample rate and channels to play music of `rate` in.
    fn format(&self, rate: u32) -> (u32, u16) {
        match self {
            #[cfg(any(test, feature = "lab"))]
            Self::Silent => (rate.max(44_100), 2),
            // The equalizer is made for 44.1 kHz and more.
            #[cfg(target_os = "linux")]
            Self::Server(..) => (rate.max(44_100), pulse::CHANNELS),
            Self::Device(_, config) => (config.sample_rate, config.channels),
        }
    }

    fn play(
        self,
        rate: u32,
        title: &str,
        lost: Arc<AtomicBool>,
        #[allow(unused_mut)]
        mut fill: impl FnMut(&mut [f32]) + Send + 'static,
    ) -> Result<Stream, String> {
        match self {
            #[cfg(any(test, feature = "lab"))]
            Self::Silent => {
                let stream = Arc::new(());
                let playing = Arc::downgrade(&stream);
                #[cfg(test)]
                let title = title.to_owned();
                thread::spawn(move || {
                    let mut buffer = vec![0.; rate as usize / 100 * 2];
                    let mut next = Instant::now();
                    while playing.strong_count() > 0 {
                        fill(&mut buffer);
                        #[cfg(test)]
                        clicks::TAPES.lock().unwrap().entry(title.clone()).or_default().extend(&buffer);
                        next += Duration::from_millis(10);
                        thread::sleep(next.saturating_duration_since(Instant::now()));
                    }
                });
                Ok(Stream::Silent { _stream: stream })
            }
            #[cfg(target_os = "linux")]
            Self::Server(server, sink) => {
                pulse::play(&server, sink.as_deref(), rate, title, fill).map(Stream::Server)
            }
            Self::Device(device, config) => {
                let fill = Arc::new(Mutex::new(fill));
                let build = |config: cpal::StreamConfig| {
                    let fill = fill.clone();
                    #[cfg(target_os = "windows")]
                    let mut boost = mmcss::Boost::new();
                    device.build_output_stream(
                        config,
                        move |output: &mut [f32], _| {
                            #[cfg(target_os = "windows")]
                            boost.ensure();
                            if let Ok(mut fill) = fill.lock() {
                                fill(output);
                            } else {
                                output.fill(0.);
                            }
                        },
                        on_stream_error(&lost),
                        None,
                    )
                };
                let stream = match build(config) {
                    Ok(stream) => stream,
                    Err(first) => {
                        if config.buffer_size != cpal::BufferSize::Default {
                            let retry = cpal::StreamConfig {
                                buffer_size: cpal::BufferSize::Default,
                                ..config
                            };
                            build(retry).map_err(|e| format!("build output stream: {first}; retry: {e}"))?
                        } else {
                            return Err(format!("build output stream: {first}"));
                        }
                    }
                };
                stream.play().map_err(|e| format!("play stream: {e}"))?;
                Ok(Stream::Device {
                    _stream: stream,
                    _device: device,
                })
            }
        }
    }
}

/// ALSA lists a device once for every way to open it, a dozen times in all. `sysdefault` takes any
/// format and shares the device with other apps. What it leaves out, like HDMI, has `plughw`,
/// which at least takes any format.
#[cfg(target_os = "linux")]
fn one_way_each(list: Vec<(String, String)>) -> Vec<(String, String)> {
    let shared = |id: &str| id.starts_with("alsa:sysdefault:CARD=");
    // Some systems list cards by name and by number. By number is what cpal adds to all of them.
    let direct = |id: &str| {
        id.strip_prefix("alsa:plughw:CARD=")
            .is_some_and(|card| card.starts_with(|c: char| c.is_ascii_digit()))
    };
    let names: HashSet<_> = list
        .iter()
        .filter(|(id, _)| shared(id))
        .map(|(_, name)| name.clone())
        .collect();
    list.into_iter()
        .filter(|(id, name)| shared(id) || direct(id) && !names.contains(name))
        .collect()
}

impl Player {
    /// Stable host ID and user-facing name of each local audio output.
    pub fn outputs() -> Vec<(String, String)> {
        #[cfg(any(test, feature = "lab"))]
        if silent() {
            return ["Headphones", "Speakers"].map(|name| (name.into(), name.into())).to_vec();
        }
        #[cfg(target_os = "linux")]
        if let Some(server) = pulse::connect() {
            return pulse::outputs(&server);
        }
        let host = cpal::default_host();
        let Ok(devices) = host.output_devices() else {
            return Vec::new();
        };
        let list = devices
            .filter_map(|d| {
                Some((
                    d.id().ok()?.to_string(),
                    d.description().ok()?.name().to_owned(),
                ))
            })
            .collect();
        #[cfg(target_os = "linux")]
        let list = one_way_each(list);
        list
    }

    pub fn play(samples: &[f32], sample_rate: u32, channels: u16) -> Result<Self, String> {
        Self::play_on(samples, sample_rate, channels, None)
    }

    pub fn play_on(
        samples: &[f32],
        sample_rate: u32,
        channels: u16,
        id: Option<&str>,
    ) -> Result<Self, String> {
        Self::play_with_eq(
            samples,
            sample_rate,
            channels,
            id,
            Arc::new(EqShared::new()),
        )
    }

    pub fn play_with_eq(
        samples: &[f32],
        sample_rate: u32,
        channels: u16,
        id: Option<&str>,
        eq: Arc<EqShared>,
    ) -> Result<Self, String> {
        Self::play_owned(
            samples.to_vec(),
            sample_rate,
            channels,
            id,
            eq,
            1.,
            "Rustify",
        )
    }

    /// `title` is what mixers call the stream.
    pub fn play_owned(
        source: Vec<f32>,
        sample_rate: u32,
        channels: u16,
        id: Option<&str>,
        eq: Arc<EqShared>,
        initial_volume: f32,
        title: &str,
    ) -> Result<Self, String> {
        let output = Output::find(id)?;
        let src_channels = channels.max(1) as usize;
        let src_rate = sample_rate.max(1);
        let (out_rate, out_channels) = output.format(src_rate);
        let src_frames = (source.len() / src_channels) as u64;
        let lost = Arc::new(AtomicBool::new(false));
        let total_out_frames = src_frames as u64 * out_rate as u64 / src_rate as u64;
        let ratio = src_rate as f64 / out_rate as f64;
        let position = Arc::new(AtomicU64::new(0));
        let playing = Arc::new(AtomicBool::new(true));
        let finished = Arc::new(AtomicBool::new(false));
        let volume = Arc::new(AtomicU32::new(initial_volume.clamp(0., 1.5).to_bits()));
        let gain = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let pos = position.clone();
        let plying = playing.clone();
        let fin = finished.clone();
        let vol = volume.clone();
        let gain_state = gain.clone();
        let eq_rt = eq.clone();
        let fade_step = 1.0 / (FADE_SECS * out_rate.max(1) as f32).max(1.0);
        let mut fx = EqRuntime::new(eq_rt, out_rate as f32, out_channels as usize);
        let mut level = initial_volume.clamp(0., 1.5);
        let mut splice = Splice::new(out_channels as usize, out_rate);
        let mut next = 0;
        let stream = output.play(out_rate, title, lost.clone(), move |output: &mut [f32]| {
            fx.begin_buffer();
            let frames = output.len() / out_channels as usize;
            let out_ch = out_channels as usize;
            let playing_now = plying.load(Ordering::Relaxed);
            let mut fade = f32::from_bits(gain_state.load(Ordering::Relaxed));
            let volume = f32::from_bits(vol.load(Ordering::Relaxed));
            if !playing_now && fade <= 0.0001 {
                gain_state.store(0f32.to_bits(), Ordering::Relaxed);
                level = volume;
                splice.silence(output);
                return;
            }
            let target = if playing_now { 1.0 } else { 0.0 };
            let mut frame = pos.load(Ordering::Relaxed);
            if frame != next {
                splice.cut();
                fade = 0.;
            }
            let mut played = frames;
            for i in 0..frames {
                if fade < target {
                    fade = (fade + fade_step).min(target);
                } else if fade > target {
                    fade = (fade - fade_step).max(target);
                }
                if frame >= total_out_frames {
                    fin.store(true, Ordering::Relaxed);
                }
                if frame >= total_out_frames || !playing_now && fade <= 0.0001 {
                    played = i;
                    break;
                }
                let src_pos = frame as f64 * ratio;
                let i0 = src_pos.floor() as u64;
                let frac = (src_pos - i0 as f64) as f32;
                let i1 = (i0 + 1).min(src_frames.saturating_sub(1));
                let base0 = i0 as usize * src_channels;
                let base1 = i1 as usize * src_channels;
                level += (volume - level).clamp(-fade_step, fade_step);
                for c in 0..out_ch {
                    let sc = c % src_channels;
                    let s0 = *source.get(base0 + sc).unwrap_or(&0.0);
                    let s1 = *source.get(base1 + sc).unwrap_or(&s0);
                    output[i * out_ch + c] = s0 + (s1 - s0) * frac;
                }
                let out = &mut output[i * out_ch..(i + 1) * out_ch];
                fx.frame(out, level * fade);
                splice.frame(out);
                frame += 1;
            }
            if played < frames {
                splice.cut();
                splice.silence(&mut output[played * out_ch..]);
            }
            next = frame;
            pos.store(frame, Ordering::Relaxed);
            gain_state.store(fade.to_bits(), Ordering::Relaxed);
        })?;
        Ok(Self {
            inner: PlayerInner::Full(FullInner {
                stream,
                out_rate,
                src_frames,
                src_rate,
                position,
                playing,
                finished,
                volume,
                gain,
                eq,
            }),
            lost,
        })
    }

    /// Decode and resample on a worker, buffering at most 500 ms of output.
    pub fn play_stream(data: Arc<Vec<u8>>, duration_ms: u64) -> Result<Self, String> {
        Self::play_stream_on(data, duration_ms, None)
    }

    pub fn play_stream_on(
        data: Arc<Vec<u8>>,
        duration_ms: u64,
        id: Option<&str>,
    ) -> Result<Self, String> {
        Self::play_stream_with_eq(data, duration_ms, id, Arc::new(EqShared::new()))
    }

    pub fn play_stream_with_eq(
        data: Arc<Vec<u8>>,
        duration_ms: u64,
        id: Option<&str>,
        eq: Arc<EqShared>,
    ) -> Result<Self, String> {
        Self::play_decoder(
            StreamDecoder::audio(data)?,
            duration_ms,
            id,
            eq,
            1.,
            "Rustify",
        )
    }

    /// `title` is what mixers call the stream.
    pub fn play_decoder(
        reader: StreamDecoder,
        duration_ms: u64,
        id: Option<&str>,
        eq: Arc<EqShared>,
        initial_volume: f32,
        title: &str,
    ) -> Result<Self, String> {
        let duration_ms = if duration_ms == 0 {
            reader.duration_ms
        } else {
            duration_ms
        };
        let output = Output::find(id)?;
        let (out_rate, out_channels) = output.format(reader.rate);
        let out_ch = out_channels.max(1) as usize;
        let song = Arc::new(Song::new(out_rate, out_ch, duration_ms));
        let shared = Arc::new(StreamShared {
            mix: Mutex::new(Mix::new(song.clone(), out_ch)),
            position_out: AtomicU64::new(0),
            handovers: AtomicU64::new(0),
            mixing: AtomicBool::new(false),
            playing: AtomicBool::new(true),
            finished: AtomicBool::new(false),
            volume: AtomicU32::new(initial_volume.clamp(0., 1.5).to_bits()),
            gain: AtomicU32::new(0.0f32.to_bits()),
            eq,
        });
        let sh = shared.clone();
        let fade_step = 1.0 / (FADE_SECS * out_rate.max(1) as f32).max(1.0);
        let eq_rt = shared.eq.clone();
        let mut fx = EqRuntime::new(eq_rt, out_rate as f32, out_ch);
        let mut level = initial_volume.clamp(0., 1.5);
        let mut splice = Splice::new(out_ch, out_rate);
        let mut blender = Blender::new(out_rate, out_ch);
        let mut cuts = 0;
        let lost = Arc::new(AtomicBool::new(false));
        let stream = output.play(out_rate, title, lost.clone(), move |output: &mut [f32]| {
            fx.begin_buffer();
            let frames = output.len() / out_ch;
            let playing_now = sh.playing.load(Ordering::Relaxed);
            let mut fade = f32::from_bits(sh.gain.load(Ordering::Relaxed));
            let volume = f32::from_bits(sh.volume.load(Ordering::Relaxed));
            if !playing_now && fade <= 0.0001 {
                sh.gain.store(0f32.to_bits(), Ordering::Relaxed);
                level = volume;
                splice.silence(output);
                return;
            }
            let target = if playing_now { 1.0 } else { 0.0 };
            let wanted = if playing_now {
                frames
            } else {
                frames.min((fade / fade_step).ceil() as usize)
            };
            let Ok(mut mix) = sh.mix.lock() else {
                output.fill(0.);
                return;
            };
            if std::mem::replace(&mut cuts, mix.cuts) != mix.cuts {
                splice.cut();
                fade = 0.;
            }
            let count = mix.fill(&mut output[..wanted * out_ch], &mut blender);
            // The position comes last, so whoever reads that of a new song also learns about the song.
            sh.handovers.store(mix.handovers, Ordering::Release);
            sh.mixing.store(mix.is_mixing(), Ordering::Release);
            sh.position_out.store(mix.position(), Ordering::Release);
            if playing_now && mix.is_over() {
                sh.finished.store(true, Ordering::Relaxed);
            }
            drop(mix);
            for frame in output[..count].chunks_exact_mut(out_ch) {
                fade = if playing_now {
                    (fade + fade_step).min(target)
                } else {
                    (fade - fade_step).max(target)
                };
                level += (volume - level).clamp(-fade_step, fade_step);
                fx.frame(frame, level * fade);
                splice.frame(frame);
            }
            if count < output.len() {
                splice.cut();
                fade = 0.;
                splice.silence(&mut output[count..]);
            }
            sh.gain.store(fade.to_bits(), Ordering::Relaxed);
        })?;
        thread::spawn(move || run_stream_producer(reader, song, out_rate, out_channels));
        Ok(Self {
            inner: PlayerInner::Stream(StreamInner {
                stream,
                shared,
                out_rate,
                seen_handovers: AtomicU64::new(0),
            }),
            lost,
        })
    }

    /// Mixes the start of another song into the end of this one, in the same stream. Replaces a
    /// blend that has not begun. `false` when there is nothing to blend.
    pub fn blend_into(&self, reader: StreamDecoder, duration_ms: u64, blend: Blend) -> bool {
        let PlayerInner::Stream(s) = &self.inner else { return false };
        // The stream keeps the rate it was opened with, and going far below that of a song without a
        // filter is heard.
        if reader.rate > s.out_rate * 5 / 4 {
            return false;
        }
        let duration_ms = if duration_ms == 0 { reader.duration_ms } else { duration_ms };
        let Ok(mix) = s.shared.mix.lock() else { return false };
        let (song_ms, channels) = (mix.song.duration_ms, mix.channels);
        drop(mix);
        let Some(blend) = blend.fit(song_ms, duration_ms) else { return false };
        let frames = |ms: u64| ms * s.out_rate as u64 / 1000;
        let length = frames(blend.length_ms);
        let song = Arc::new(Song::new(s.out_rate, channels, duration_ms));
        if let Ok(mut q) = song.queue.lock() {
            q.tempo = Tempo::matched(frames(blend.enter_ms), blend.speed, length, s.out_rate);
            q.generation = 1;
        }
        let next = Next { song: song.clone(), blend, leave: frames(blend.leave_ms), length, at: 0 };
        let Ok(mut mix) = s.shared.mix.lock() else { return false };
        if mix.is_mixing() {
            return false;
        }
        let old = mix.next.replace(next);
        drop(mix);
        if let Some(old) = old {
            old.song.stop();
        }
        let out_rate = s.out_rate;
        thread::spawn(move || run_stream_producer(reader, song, out_rate, channels as u16));
        true
    }

    /// Forgets the song that was to be mixed in. `false` when it already sounds.
    pub fn drop_next(&self) -> bool {
        let PlayerInner::Stream(s) = &self.inner else { return true };
        let Ok(mut mix) = s.shared.mix.lock() else { return true };
        if let Some(next) = mix.next.take_if(|next| next.at == 0) {
            next.song.stop();
        }
        mix.next.is_none()
    }

    /// Two songs sound.
    pub fn is_mixing(&self) -> bool {
        matches!(&self.inner, PlayerInner::Stream(s) if s.shared.mixing.load(Ordering::Acquire))
    }

    /// Whether the incoming song took over since the last call. From then on everything here is
    /// about that song.
    pub fn take_handover(&self) -> bool {
        let PlayerInner::Stream(s) = &self.inner else { return false };
        let now = s.shared.handovers.load(Ordering::Acquire);
        s.seen_handovers.swap(now, Ordering::Relaxed) != now
    }

    /// What takes the sound, for bug reports.
    pub fn backend(&self) -> &'static str {
        let (PlayerInner::Full(FullInner { stream, .. }) | PlayerInner::Stream(StreamInner { stream, .. })) = &self.inner;
        match stream {
            #[cfg(any(test, feature = "lab"))]
            Stream::Silent { .. } => "silent lab output",
            #[cfg(target_os = "linux")]
            Stream::Server(_) => "PulseAudio protocol",
            Stream::Device { .. } => cpal::default_host().id().name(),
        }
    }

    pub fn set_volume(&self, value: f32) {
        let bits = value.clamp(0.0, 1.5).to_bits();
        match &self.inner {
            PlayerInner::Full(f) => f.volume.store(bits, Ordering::Relaxed),
            PlayerInner::Stream(s) => s.shared.volume.store(bits, Ordering::Relaxed),
        }
    }

    pub fn volume(&self) -> f32 {
        let bits = match &self.inner {
            PlayerInner::Full(f) => f.volume.load(Ordering::Relaxed),
            PlayerInner::Stream(s) => s.shared.volume.load(Ordering::Relaxed),
        };
        f32::from_bits(bits)
    }

    /// Updates the six-band equalizer; changes are picked up smoothly by the
    /// realtime callback without restarting playback.
    pub fn set_equalizer(&self, enabled: bool, gains: &[f32; EQ_BANDS]) {
        match &self.inner {
            PlayerInner::Full(f) => f.eq.set(enabled, gains),
            PlayerInner::Stream(s) => s.shared.eq.set(enabled, gains),
        }
    }

    pub fn position_ms(&self) -> u64 {
        let (stream, frames, rate) = match &self.inner {
            PlayerInner::Full(f) => (&f.stream, &*f.position, f.out_rate),
            PlayerInner::Stream(s) => (&s.stream, &s.shared.position_out, s.out_rate),
        };
        let ms = frames.load(Ordering::Acquire) * 1000 / rate.max(1) as u64;
        match stream {
            // What the server still holds was not heard yet, and lyrics would run ahead of it.
            #[cfg(target_os = "linux")]
            Stream::Server(_) => ms.saturating_sub(pulse::BUFFER.as_millis() as u64),
            _ => ms,
        }
    }

    pub fn total_ms(&self) -> u64 {
        match &self.inner {
            PlayerInner::Full(f) => f.src_frames * 1000 / f.src_rate.max(1) as u64,
            PlayerInner::Stream(s) => s.shared.mix.lock().map_or(0, |mix| mix.shown().duration_ms),
        }
    }

    pub fn is_finished(&self) -> bool {
        match &self.inner {
            PlayerInner::Full(f) => f.finished.load(Ordering::Relaxed),
            PlayerInner::Stream(s) => s.shared.finished.load(Ordering::Relaxed),
        }
    }

    /// The sound server went away, as when PipeWire restarts. Only a new player will be heard.
    pub fn is_lost(&self) -> bool {
        let stream = match &self.inner {
            PlayerInner::Full(f) => &f.stream,
            PlayerInner::Stream(s) => &s.stream,
        };
        match stream {
            #[cfg(any(test, feature = "lab"))]
            Stream::Silent { .. } => false,
            #[cfg(target_os = "linux")]
            Stream::Server(stream) => stream.is_lost(),
            Stream::Device { .. } => self.lost.load(Ordering::Relaxed),
        }
    }

    pub fn stream_error(&self) -> Option<String> {
        match &self.inner {
            PlayerInner::Stream(s) => s.shared.mix.lock().ok()?.shown().queue.lock().ok()?.error.clone(),
            PlayerInner::Full(_) => None,
        }
    }

    pub fn toggle_pause(&self) -> bool {
        match &self.inner {
            PlayerInner::Full(f) => {
                let now = !f.playing.load(Ordering::Relaxed);
                f.playing.store(now, Ordering::Relaxed);
                now
            }
            PlayerInner::Stream(s) => {
                let now = !s.shared.playing.load(Ordering::Relaxed);
                s.shared.playing.store(now, Ordering::Relaxed);
                now
            }
        }
    }

    pub fn pause(&self) {
        match &self.inner {
            PlayerInner::Full(f) => f.playing.store(false, Ordering::Relaxed),
            PlayerInner::Stream(s) => s.shared.playing.store(false, Ordering::Relaxed),
        }
    }

    pub fn resume(&self) {
        match &self.inner {
            PlayerInner::Full(f) => f.playing.store(true, Ordering::Relaxed),
            PlayerInner::Stream(s) => s.shared.playing.store(true, Ordering::Relaxed),
        }
    }

    /// Fades the current output to silence without cutting the waveform, then
    /// waits up to `wait` for the audio callback to reach zero gain.
    pub fn fade_out(&self, wait: Duration) {
        match &self.inner {
            PlayerInner::Full(f) => f.playing.store(false, Ordering::Relaxed),
            PlayerInner::Stream(s) => s.shared.playing.store(false, Ordering::Relaxed),
        }
        let start = Instant::now();
        while start.elapsed() < wait {
            let gain = match &self.inner {
                PlayerInner::Full(f) => f32::from_bits(f.gain.load(Ordering::Relaxed)),
                PlayerInner::Stream(s) => f32::from_bits(s.shared.gain.load(Ordering::Relaxed)),
            };
            if gain <= 0.001 {
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }
    }

    pub fn seek_ms(&self, ms: u64) -> Result<(), String> {
        match &self.inner {
            PlayerInner::Full(f) => {
                let total_out = f.src_frames * f.out_rate as u64 / f.src_rate as u64;
                let frame = (ms * f.out_rate as u64 / 1000).min(total_out);
                f.position.store(frame, Ordering::Relaxed);
                f.finished.store(false, Ordering::Relaxed);
                Ok(())
            }
            PlayerInner::Stream(s) => {
                let mut mix = s.shared.mix.lock().map_err(|_| "audio queue unavailable")?;
                let target = ms * s.out_rate as u64 / 1000;
                let total = match mix.shown().duration_ms {
                    0 => target,
                    ms => ms * s.out_rate as u64 / 1000,
                };
                let target = target.min(total);
                mix.seek(target)?;
                s.shared.mixing.store(false, Ordering::Release);
                s.shared.position_out.store(target, Ordering::Release);
                s.shared.finished.store(false, Ordering::Relaxed);
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod clicks {
    use super::*;
    use std::collections::HashMap;

    /// What every stream would have sent to the speakers, by its title.
    pub static TAPES: std::sync::LazyLock<Mutex<HashMap<String, Vec<f32>>>> = std::sync::LazyLock::new(Default::default);
    const RATE: u32 = 44_100;

    pub fn wav(rate: u32, channels: u16, samples: impl Iterator<Item = f32>) -> StreamDecoder {
        let samples: Vec<u8> = samples.flat_map(|x| ((x * 32_767.) as i16).to_le_bytes()).collect();
        let mut wav = b"RIFF".to_vec();
        wav.extend((samples.len() as u32 + 36).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0");
        wav.extend(channels.to_le_bytes());
        wav.extend([rate, rate * 2 * channels as u32].map(u32::to_le_bytes).concat());
        wav.extend((channels * 2).to_le_bytes());
        wav.extend(b"\x10\0data");
        wav.extend((samples.len() as u32).to_le_bytes());
        wav.extend(samples);
        StreamDecoder::open(Box::new(std::io::Cursor::new(wav)), "wav").unwrap()
    }
    fn tone() -> impl Iterator<Item = f32> {
        (0..RATE * 4).map(|n| (n as f32 * std::f32::consts::TAU * 220. / RATE as f32).sin() * 0.9)
    }
    /// What a listener does to a song, while it is loud.
    fn listen(player: Player, title: &str) {
        let wait = |ms| thread::sleep(Duration::from_millis(ms));
        let heard = || TAPES.lock().unwrap()[title].iter().step_by(2).copied().collect::<Vec<f32>>();
        wait(250);
        player.seek_ms(2_003).unwrap();
        wait(200);
        player.set_volume(0.2);
        wait(50);
        player.set_volume(1.);
        wait(200);
        player.pause();
        wait(30);
        // Into the fade of the pause.
        player.seek_ms(1_001).unwrap();
        wait(200);
        player.set_volume(0.);
        wait(50);
        let muted = heard().len();
        player.resume();
        wait(200);
        let heard = heard();
        assert!(heard.iter().any(|x| *x > 0.85), "it was loud");
        let jump = heard.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0., f32::max);
        assert!(jump < 0.04, "a jump of {jump}, and the tone itself makes steps of 0.028");
        let rest = heard[muted..].iter().fold(0f32, |m, x| m.max(x.abs()));
        assert!(rest < 1e-3, "muted while paused, and still {rest} on");
    }

    #[test]
    fn nothing_a_listener_does_to_a_song_clicks() {
        listen(Player::play_decoder(wav(RATE, 1, tone()), 0, None, Default::default(), 1., "song").unwrap(), "song")
    }
    #[test]
    fn nor_to_the_voice_of_the_dj() {
        listen(Player::play_owned(tone().collect(), RATE, 1, None, Default::default(), 1., "voice").unwrap(), "voice")
    }

    #[test]
    fn only_errors_that_end_the_stream_count_as_a_lost_device() {
        for (kind, lost) in [
            (cpal::ErrorKind::DeviceNotAvailable, true),
            (cpal::ErrorKind::StreamInvalidated, true),
            (cpal::ErrorKind::HostUnavailable, true),
            (cpal::ErrorKind::DeviceChanged, false),
            (cpal::ErrorKind::RealtimeDenied, false),
            (cpal::ErrorKind::Xrun, false),
        ] {
            let flag = Arc::new(AtomicBool::new(false));
            on_stream_error(&flag)(cpal::Error::new(kind));
            assert_eq!(flag.load(Ordering::Relaxed), lost, "{kind:?}");
        }
    }
}

#[cfg(test)]
mod blends {
    use super::clicks::{wav, TAPES};
    use super::*;
    use crate::{EqBlend, FilterBlend, VolumeBlend};

    const RATE: u32 = 44_100;

    fn blend(volume: VolumeBlend) -> Blend {
        Blend { leave_ms: 1000, enter_ms: 500, length_ms: 600, speed: 1., volume, eq: EqBlend::None, filter: FilterBlend::None }
    }
    fn wait(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(10), "waited in vain: {what}");
            thread::sleep(Duration::from_millis(2));
        }
    }
    fn heard(title: &str) -> Vec<f32> {
        TAPES.lock().unwrap()[title].iter().step_by(2).copied().collect()
    }

    #[test]
    fn the_incoming_song_starts_on_the_right_frame() {
        // Same format, and another rate with other channels.
        for (rate, channels) in [(RATE, 1), (48_000, 2)] {
            let title = format!("impulses {rate}");
            let impulse = |rate: u32, channels: u32, ms: u32| {
                (0..rate * 3 * channels).map(move |n| if n / channels == rate / 1000 * ms { 0.8 } else { 0. })
            };
            // At 44.1 kHz a millisecond is no whole number of frames, so `rate / 1000 * ms` is a bit early.
            let first = wav(RATE, 1, impulse(RATE, 1, 700));
            let player = Player::play_decoder(first, 0, None, Default::default(), 1., &title).unwrap();
            assert!(player.blend_into(wav(rate, channels, impulse(rate, channels as u32, 800)), 0, blend(VolumeBlend::Overlap)));
            wait("the middle of the blend", || player.take_handover());
            wait("the end of the blend", || !player.is_mixing());
            let heard = heard(&title);
            let peaks: Vec<usize> = (1..heard.len() - 1)
                .filter(|&n| heard[n] > 0.3 && heard[n] >= heard[n - 1] && heard[n] > heard[n + 1])
                .collect();
            assert_eq!(peaks.len(), 2, "{peaks:?}");
            // 1000 ms - the first impulse, + the second one - 500 ms.
            let second = (rate / 1000 * 800) as f64 * RATE as f64 / rate as f64;
            let expected = 44_100. - (44 * 700) as f64 + second - 22_050.;
            let distance = (peaks[1] - peaks[0]) as f64;
            assert!((distance - expected).abs() <= 1., "{distance} instead of {expected}");
        }
    }

    #[test]
    fn nothing_clicks_during_a_blend() {
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Then {
            Listen,
            Pause,
            SeekEarly,
            SeekLate,
            EndEarly,
        }
        let play = |volume: VolumeBlend, then: Then| {
            let title = format!("{volume:?} {then:?}");
            let tone = |hz: f32, ms: u32| {
                (0..RATE * ms / 1000).map(move |n| (n as f32 * std::f32::consts::TAU * hz / RATE as f32).sin() * 0.45)
            };
            let first = wav(RATE, 1, tone(220., if then == Then::EndEarly { 1201 } else { 4000 }));
            let player = Player::play_decoder(first, 4000, None, Default::default(), 1., &title).unwrap();
            let blend = Blend { eq: EqBlend::BassSwap, filter: FilterBlend::LowPass, ..blend(volume) };
            assert!(player.blend_into(wav(RATE, 1, tone(330., 3000)), 0, blend));
            wait("the start", || player.is_mixing());
            thread::sleep(Duration::from_millis(100));
            match then {
                Then::Listen | Then::EndEarly => {}
                Then::Pause => {
                    player.pause();
                    thread::sleep(Duration::from_millis(250));
                    let at = player.position_ms();
                    thread::sleep(Duration::from_millis(50));
                    assert!(player.is_mixing() && player.position_ms() == at, "both wait");
                    player.resume();
                }
                Then::SeekEarly => {
                    player.seek_ms(2010).unwrap();
                    assert!(!player.is_mixing() && !player.take_handover());
                    assert_eq!((player.total_ms(), player.position_ms()), (4000, 2010));
                }
                Then::SeekLate => {
                    wait("the middle", || player.take_handover());
                    assert!(player.is_mixing());
                    player.seek_ms(1510).unwrap();
                    assert!(!player.is_mixing());
                    assert_eq!((player.total_ms(), player.position_ms()), (3000, 1510));
                }
            }
            wait("the end", || !player.is_mixing());
            if matches!(then, Then::Listen | Then::Pause | Then::EndEarly) {
                assert!(player.take_handover() && player.total_ms() == 3000);
            }
            thread::sleep(Duration::from_millis(250));
            let heard = heard(&title);
            assert!(heard[heard.len() - 2000..].iter().any(|x| *x > 0.4), "{title}: it goes on");
            let jump = heard.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0., f32::max);
            assert!(jump < 0.045, "{title}: a jump of {jump}, and both tones together make steps of 0.036");
        };
        thread::scope(|scope| {
            for volume in VolumeBlend::ALL {
                for then in [Then::Listen, Then::Pause, Then::SeekEarly, Then::SeekLate, Then::EndEarly] {
                    scope.spawn(move || play(volume, then));
                }
            }
        });
    }

    fn start(reader: StreamDecoder, tempo: Option<Tempo>) -> Arc<Song> {
        let song = Arc::new(Song::new(RATE, 1, reader.duration_ms));
        if let Some(tempo) = tempo {
            let mut q = song.queue.lock().unwrap();
            (q.tempo, q.generation) = (tempo, 1);
        }
        let ours = song.clone();
        thread::spawn(move || run_stream_producer(reader, song, RATE, 1));
        wait("the decoder", || ours.queue.lock().unwrap().is_ready());
        ours
    }
    /// Plays without a clock.
    fn play(mix: &mut Mix, blender: &mut Blender, frames: usize) -> Vec<f32> {
        let mut out = vec![0.; frames];
        let mut done = 0;
        let start = Instant::now();
        while done < frames {
            assert!(start.elapsed() < Duration::from_secs(10), "the decoder never came");
            match mix.fill(&mut out[done..], blender) {
                0 => thread::sleep(Duration::from_millis(1)),
                n => done += n,
            }
        }
        out
    }
    fn next(song: Arc<Song>, blend: Blend) -> Next {
        Next { song, blend, leave: 44_100, length: 22_050, at: 0 }
    }

    #[test]
    fn the_position_in_the_song_is_right_at_another_speed_and_the_old_song_is_freed() {
        // The sound itself tells where it is from.
        let count = |rate: u32, secs: u32| (0..rate * secs).map(|n| (n % 30_000) as f32 / 32_767. + 1e-5);
        for rate in [RATE, 48_000] {
            let first = start(wav(RATE, 1, count(RATE, 3)), None);
            let old = Arc::downgrade(&first);
            let mut mix = Mix::new(first, 1);
            let mut blender = Blender::new(RATE, 1);
            let song = start(wav(rate, 1, count(rate, 20)), Some(Tempo::matched(22_050, 1.05, 22_050, RATE)));
            mix.next = Some(next(song, blend(VolumeBlend::Cut)));
            play(&mut mix, &mut blender, 44_100 + 12_000);
            assert!(mix.is_mixing() && mix.handovers == 1);
            assert!(mix.position().abs_diff(22_050 + 12_600) <= 1);
            for _ in 0..1100 {
                let expected = {
                    let q = mix.shown().queue.lock().unwrap();
                    q.tempo.position(q.played) * rate as f64 / RATE as f64 % 30_000.
                };
                let heard = play(&mut mix, &mut blender, 441)[0] as f64 * 32_767.;
                if expected < 29_998. && expected > 1. {
                    assert!((heard - expected).abs() < 1., "at {heard}, not at {expected}");
                }
            }
            assert!(!mix.is_mixing() && mix.next.is_none());
            // Half a second at 1.05 and eight that come down from there: 0.025 + 0.2 seconds ahead.
            let played = 12_000 + 1100 * 441;
            assert!(mix.position().abs_diff(22_050 + played + RATE as u64 * 225 / 1000) <= 1);
            wait("the old song to be freed", || old.strong_count() == 0);
        }
    }

    #[test]
    fn a_seek_drops_one_song_and_a_place_that_was_missed_starts_none() {
        let silence = || wav(RATE, 1, (0..RATE * 4).map(|_| 0.));
        let mut blender = Blender::new(RATE, 1);
        for (played, stays) in [(44_200, 0), (44_100 + 11_100, 1)] {
            let songs = [start(silence(), None), start(silence(), Some(Tempo::normal(0)))];
            let weak = songs.each_ref().map(Arc::downgrade);
            let [first, second] = songs;
            let mut mix = Mix::new(first, 1);
            mix.next = Some(next(second, blend(VolumeBlend::Smooth)));
            play(&mut mix, &mut blender, played);
            assert!(mix.is_mixing());
            mix.seek(60_000).unwrap();
            assert!(mix.next.is_none() && mix.position() == 60_000);
            assert!(std::ptr::eq(weak[stays].as_ptr(), &*mix.song));
            wait("the other song to be freed", || weak[1 - stays].strong_count() == 0);
            mix.song.stop();
        }
        // Behind the place, and with a decoder that brings nothing.
        let mut mix = Mix::new(start(silence(), None), 1);
        mix.next = Some(next(start(silence(), Some(Tempo::normal(0))), blend(VolumeBlend::Smooth)));
        mix.seek(44_110).unwrap();
        play(&mut mix, &mut blender, 30_000);
        assert!(!mix.is_mixing() && mix.position() == 74_110);
        mix.seek(40_000).unwrap();
        mix.next = Some(next(Arc::new(Song::new(RATE, 1, 4000)), blend(VolumeBlend::Smooth)));
        play(&mut mix, &mut blender, 30_000);
        assert!(!mix.is_mixing() && mix.handovers == 0 && mix.position() == 70_000);
    }
}

#[test]
fn a_cut_in_the_sound_does_not_click() {
    let tone = |n: usize| (n as f32 * std::f32::consts::TAU * 220. / 44_100.).cos();
    let mut splice = Splice::new(1, 44_100);
    let mut heard = Vec::new();
    let mut play = |splice: &mut Splice, x: f32| {
        let mut frame = [x];
        splice.frame(&mut frame);
        heard.push(frame[0])
    };
    (0..801).for_each(|n| play(&mut splice, tone(n)));
    // The decoder is late, and then goes on somewhere else.
    splice.cut();
    (0..400).for_each(|_| play(&mut splice, 0.));
    splice.cut();
    let step = 1. / (FADE_SECS * 44_100.);
    (0..8000).for_each(|n| play(&mut splice, tone(n + 57) * (n as f32 * step).min(1.)));
    let jump = heard.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0., f32::max);
    assert!(jump < 0.04, "a jump of {jump}, and the tone itself makes steps of 0.03");
    assert!(heard.iter().all(|x| x.abs() <= 1.), "and nothing gets louder than the music");
    assert_eq!(*heard.last().unwrap(), tone(8056), "after that the music is untouched");
}

#[cfg(test)]
mod ring_tests {
    use super::*;

    #[test]
    fn sample_ring_wraps_without_losing_order() {
        let mut ring = SampleRing::with_capacity(5);
        ring.push(&[1., 2., 3.]);
        let mut out = [0.; 2];
        assert_eq!(ring.take(&mut out), 2);
        assert_eq!(out, [1., 2.]);
        ring.push(&[4., 5., 6., 7.]);
        let mut rest = [0.; 8];
        assert_eq!(ring.take(&mut rest), 5);
        assert_eq!(&rest[..5], &[3., 4., 5., 6., 7.]);
        assert!(ring.is_empty());
        ring.push(&[8., 9., 10., 11., 12., 13.]);
        assert_eq!(ring.len(), 5);
        assert_eq!(ring.take(&mut rest), 5);
        assert_eq!(&rest[..5], &[8., 9., 10., 11., 12.]);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn alsa_devices_are_listed_once() {
        let (mic, screen) = ("fifine Microphone, USB Audio", "HDA ATI HDMI, PL2445H");
        let list = [
            (
                "alsa:null",
                "Discard all samples (playback) or generate zero samples (capture)",
            ),
            ("alsa:default", "Default ALSA Output"),
            ("alsa:plughw:CARD=HDMI,DEV=10", screen),
            ("alsa:sysdefault:CARD=Microphone", mic),
            ("alsa:front:CARD=Microphone,DEV=0", mic),
            ("alsa:surround51:CARD=Microphone,DEV=0", mic),
            ("alsa:hdmi:CARD=HDMI,DEV=4", screen),
            ("alsa:hw:CARD=0,DEV=0", mic),
            ("alsa:plughw:CARD=0,DEV=0", mic),
            // Two screens of the same model.
            ("alsa:plughw:CARD=2,DEV=10", screen),
            ("alsa:plughw:CARD=2,DEV=11", screen),
        ];
        let list = list
            .map(|(id, name)| (id.to_owned(), name.to_owned()))
            .to_vec();
        let ids: Vec<_> = one_way_each(list).into_iter().map(|(id, _)| id).collect();
        assert_eq!(
            ids,
            [
                "alsa:sysdefault:CARD=Microphone",
                "alsa:plughw:CARD=2,DEV=10",
                "alsa:plughw:CARD=2,DEV=11"
            ]
        );
    }
}

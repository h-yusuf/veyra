//! On-demand Network popover test using macOS's networkQuality tool.

use super::draw::{font, rect, W};
use super::speed_gauge::{Direction, Reading, SpeedGauge};
use crate::collect::netextra;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAccessibility, NSButton, NSCellImagePosition, NSColor, NSImage, NSTextField, NSView};
use objc2_foundation::{NSData, NSDictionary, NSJSONReadingOptions, NSJSONSerialization, NSNumber, NSRect, NSString, NSTimer};
use std::cell::RefCell;
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::process::{Child, Command, Stdio};
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

const MAX_OUTPUT: u64 = 64 * 1024;
const TEST_TIMEOUT: Duration = Duration::from_secs(45);
const SAMPLE_INTERVAL: Duration = Duration::from_millis(400);

struct Speeds {
    download: f64,
    upload: f64,
}

impl Speeds {
    fn parse(output: Vec<u8>) -> Option<Self> {
        let data = NSData::from_vec(output);
        let value = NSJSONSerialization::JSONObjectWithData_options_error(&data, NSJSONReadingOptions::empty()).ok()?;
        let result = value.downcast_ref::<NSDictionary>()?;
        if result.objectForKey(&NSString::from_str("error_code")).is_some() {
            return None;
        }
        let mbps = |key: &str| {
            let value = result.objectForKey(&NSString::from_str(key))?;
            let bps = value.downcast_ref::<NSNumber>()?.doubleValue();
            (bps.is_finite() && bps >= 0.0).then_some(bps / 1_000_000.0)
        };
        Some(Self { download: mbps("dl_throughput")?, upload: mbps("ul_throughput")? })
    }
}

struct Run {
    child: Child,
    output: Vec<u8>,
    start: Instant,
}

impl Run {
    fn start() -> io::Result<Self> {
        Self::spawn(Command::new("/usr/bin/networkQuality").args(["-c", "-s"]))
    }

    fn spawn(command: &mut Command) -> io::Result<Self> {
        let child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let run = Self { child, output: Vec::new(), start: Instant::now() };
        let fd = run.child.stdout.as_ref().expect("piped output").as_raw_fd();
        // AppKit polls this pipe from a timer. A slow or stalled test must leave the UI responsive.
        if unsafe { libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK) } == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(run)
    }

    fn poll(&mut self) -> Result<Option<Speeds>, &'static str> {
        let status = self.child.try_wait().map_err(|_| "Speed test failed")?;
        let stdout = self.child.stdout.as_mut().expect("piped output");
        match stdout.take(MAX_OUTPUT - self.output.len() as u64).read_to_end(&mut self.output) {
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(_) => return Err("Speed test failed"),
        }
        if self.output.len() as u64 == MAX_OUTPUT {
            return Err("Speed test failed");
        }
        if let Some(status) = status {
            if status.success() {
                return Speeds::parse(std::mem::take(&mut self.output)).map(Some).ok_or("Speed test failed. Try again.");
            }
            return Err("Speed test failed. Try again.");
        }
        if self.start.elapsed() >= TEST_TIMEOUT {
            return Err("Speed test timed out");
        }
        Ok(None)
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(Some(_))) {
            return;
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Snapshots are restricted to the benchmark's PID and never run on the AppKit thread.
struct LiveTraffic {
    readings: Receiver<Reading>,
    _stop: Sender<()>,
}

impl LiveTraffic {
    fn start(pid: u32) -> Option<Self> {
        let (out, readings) = mpsc::sync_channel(2);
        let (stop, stopped) = mpsc::channel();
        std::thread::Builder::new().name("speed-test-traffic".into()).spawn(move || {
            let mut last = None;
            let mut direction = Direction::Download;
            loop {
                if let Some(bytes) = netextra::process_bytes(pid as i32) {
                    let now = Instant::now();
                    if let Some((old_time, old_bytes)) = last.replace((now, bytes)) {
                        if let Some(reading) = live_reading(direction, old_bytes, bytes, now.duration_since(old_time)) {
                            direction = reading.direction;
                            let _ = out.try_send(reading);
                        }
                    }
                }
                if !matches!(stopped.recv_timeout(SAMPLE_INTERVAL), Err(RecvTimeoutError::Timeout)) {
                    break;
                }
            }
        }).ok()?;
        Some(Self { readings, _stop: stop })
    }
}

fn live_reading(direction: Direction, previous: (u64, u64), current: (u64, u64), elapsed: Duration) -> Option<Reading> {
    // nettop sums the live flows, so counters can reset when Apple switches phases.
    let rx = current.0.checked_sub(previous.0)? as f64 * 8.0 / elapsed.as_secs_f64() / 1_000_000.0;
    let tx = current.1.checked_sub(previous.1)? as f64 * 8.0 / elapsed.as_secs_f64() / 1_000_000.0;
    if !rx.is_finite() || !tx.is_finite() {
        return None;
    }
    // networkQuality -s tests download first. Ignore transmit acknowledgements during download.
    if direction == Direction::Upload || (tx > 0.5 && tx > rx * 2.0) {
        Some(Reading { direction: Direction::Upload, mbps: tx })
    } else {
        Some(Reading { direction: Direction::Download, mbps: rx })
    }
}

pub(super) struct SpeedTest {
    view: Retained<NSView>,
    gauge: Retained<SpeedGauge>,
    button: Retained<NSButton>,
    start_icon: Option<Retained<NSImage>>,
    cancel_icon: Option<Retained<NSImage>>,
    status: Retained<NSTextField>,
    upload: Retained<NSTextField>,
    run: RefCell<Option<Run>>,
    live: RefCell<Option<LiveTraffic>>,
    timer: RefCell<Option<Retained<NSTimer>>>,
}

impl SpeedTest {
    pub const HEIGHT: f64 = 32.0;

    pub fn new(mtm: MainThreadMarker, target: &AnyObject, frame: NSRect) -> Rc<Self> {
        let view = NSView::initWithFrame(NSView::alloc(mtm), frame);
        let gauge = SpeedGauge::new(mtm, rect(0.0, Self::HEIGHT, frame.size.width, frame.size.height - Self::HEIGHT));
        view.addSubview(&gauge);
        let title = NSString::from_str("Speed Test");
        let button = unsafe {
            NSButton::buttonWithTitle_target_action(&title, Some(target), Some(sel!(runSpeedTest:)), mtm)
        };
        let start_icon = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str("speedometer"), Some(&title));
        let cancel = NSString::from_str("Cancel Speed Test");
        let cancel_icon = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str("xmark.circle"), Some(&cancel));
        let mut button_width = 104.0;
        if start_icon.is_some() && cancel_icon.is_some() {
            button.setBordered(false);
            button_width = 28.0;
        }
        button.setContentTintColor(Some(&NSColor::textColor()));
        button.setFrame(rect(0.0, 4.0, button_width, 24.0));
        view.addSubview(&button);
        let label = |y| {
            let label = NSTextField::labelWithString(&NSString::from_str(""), mtm);
            label.setFont(Some(&font(11.0, W::Regular)));
            label.setTextColor(Some(&NSColor::textColor()));
            label.setFrame(rect(button_width + 4.0, y, frame.size.width - button_width - 4.0, 15.0));
            label.setHidden(true);
            view.addSubview(&label);
            label
        };
        let status = label(9.0);
        let upload = label(1.0);
        let this = Rc::new(Self {
            view, gauge, button, start_icon, cancel_icon, status, upload,
            run: RefCell::new(None), live: RefCell::new(None), timer: RefCell::new(None),
        });
        this.update_button(false);
        this
    }

    pub fn view(&self) -> &NSView {
        &self.view
    }

    pub fn is_running(&self) -> bool {
        self.run.borrow().is_some()
    }

    fn update_button(&self, running: bool) {
        let title = if running { "Cancel Speed Test" } else { "Speed Test" };
        let tip = if running { title } else { "Speed Test: Measure download and upload using Apple’s servers. This test uses internet data." };
        let title = NSString::from_str(title);
        self.button.setTitle(&NSString::from_str(if running { "Cancel" } else { "Speed Test" }));
        self.button.setAccessibilityLabel(Some(&title));
        self.button.setToolTip(Some(&NSString::from_str(tip)));
        if self.start_icon.is_some() && self.cancel_icon.is_some() {
            self.button.setImage(if running { self.cancel_icon.as_deref() } else { self.start_icon.as_deref() });
            self.button.setImagePosition(NSCellImagePosition::ImageOnly);
        }
    }

    fn show_gauge(&self, running: bool) {
        self.gauge.setHidden(!running);
        self.update_button(running);
        if let Some(panel) = unsafe { self.view.superview() } {
            panel.setNeedsDisplay(true);
        }
    }

    fn display(&self, status: &str, upload: Option<&str>) {
        let mut origin = self.status.frame().origin;
        origin.y = if upload.is_some() { 16.0 } else { 9.0 };
        self.status.setFrameOrigin(origin);
        self.status.setStringValue(&NSString::from_str(status));
        self.status.setHidden(status.is_empty());
        self.upload.setStringValue(&NSString::from_str(upload.unwrap_or_default()));
        self.upload.setHidden(upload.is_none());
    }

    pub fn toggle(self: &Rc<Self>) {
        if self.is_running() {
            self.stop();
            self.display("Test cancelled", None);
            return;
        }
        let Ok(run) = Run::start() else {
            self.display("Couldn’t start speed test", None);
            return;
        };
        *self.live.borrow_mut() = LiveTraffic::start(run.child.id());
        *self.run.borrow_mut() = Some(run);
        self.display("", None);
        self.gauge.reset();
        self.show_gauge(true);

        let test = Rc::downgrade(self);
        let poll = RcBlock::new(move |timer: NonNull<NSTimer>| {
            if let Some(test) = test.upgrade() {
                test.poll();
            } else {
                unsafe { timer.as_ref() }.invalidate();
            }
        });
        *self.timer.borrow_mut() = Some(unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.05, true, &poll) });
    }

    fn poll(&self) {
        let outcome = self.run.borrow_mut().as_mut().map(Run::poll);
        let Some(outcome) = outcome else { return };
        match outcome {
            Ok(None) => {
                if let Some(reading) = self.live.borrow().as_ref().and_then(|live| live.readings.try_iter().last()) {
                    self.gauge.update(reading);
                }
                self.gauge.animate();
                return;
            }
            Ok(Some(speeds)) => self.display(
                &format!("Download {:.1} Mbps", speeds.download),
                Some(&format!("Upload {:.1} Mbps", speeds.upload)),
            ),
            Err(error) => self.display(error, None),
        }
        self.stop();
    }

    pub fn stop(&self) {
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.invalidate();
        }
        self.live.borrow_mut().take();
        self.run.borrow_mut().take();
        self.show_gauge(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sequential_download_and_upload_from_subprocess() {
        let mut run = Run::spawn(Command::new("/usr/bin/printf").arg(r#"{"dl_throughput":125500000,"ul_throughput":24000000}"#)).unwrap();
        // Wait for the fixture to exit so the test does not depend on scheduling.
        assert!(run.child.wait().unwrap().success());
        let speeds = run.poll().unwrap().unwrap();
        assert_eq!(speeds.download, 125.5);
        assert_eq!(speeds.upload, 24.0);
    }

    #[test]
    fn rejects_error_responses_and_incomplete_results() {
        for response in [
            r#"{"error_domain":"NSURLErrorDomain","error_code":-1003}"#,
            r#"{"dl_throughput":125500000}"#,
            r#"{"dl_throughput":125500000,"ul_throughput":-1}"#,
            "not JSON",
        ] {
            assert!(Speeds::parse(response.as_bytes().to_vec()).is_none(), "{response}");
        }
    }

    #[test]
    fn idle_child_keeps_polling_until_timeout() {
        let mut run = Run::spawn(Command::new("/bin/sleep").arg("60")).unwrap();
        assert!(matches!(run.poll(), Ok(None)));
        run.start -= TEST_TIMEOUT;
        assert!(matches!(run.poll(), Err("Speed test timed out")));
    }

    #[test]
    fn live_throughput_tracks_test_direction_and_handles_counter_resets() {
        let interval = Duration::from_millis(500);
        let download = live_reading(Direction::Download, (0, 0), (5_000_000, 50_000), interval).unwrap();
        assert_eq!(download.direction, Direction::Download);
        assert_eq!(download.mbps, 80.0);
        assert!(live_reading(Direction::Download, (5_000_000, 50_000), (50_000, 100_000), interval).is_none());
        let upload = live_reading(download.direction, (50_000, 100_000), (80_000, 2_600_000), interval).unwrap();
        assert_eq!(upload.direction, Direction::Upload);
        assert_eq!(upload.mbps, 40.0);
        let pause = live_reading(upload.direction, (80_000, 2_600_000), (100_000, 2_600_000), interval).unwrap();
        assert_eq!(pause.direction, Direction::Upload);
        assert_eq!(pause.mbps, 0.0);
    }
}

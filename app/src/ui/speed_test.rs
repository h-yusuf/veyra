//! On-demand Network popover test using macOS's networkQuality tool.

use super::draw::{font, rect, W};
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
use std::time::{Duration, Instant};

const MAX_OUTPUT: u64 = 64 * 1024;
const TEST_TIMEOUT: Duration = Duration::from_secs(45);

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

pub(super) struct SpeedTest {
    view: Retained<NSView>,
    button: Retained<NSButton>,
    status: Retained<NSTextField>,
    upload: Retained<NSTextField>,
    run: RefCell<Option<Run>>,
}

impl SpeedTest {
    pub const HEIGHT: f64 = 32.0;

    pub fn new(mtm: MainThreadMarker, target: &AnyObject, frame: NSRect) -> Rc<Self> {
        let view = NSView::initWithFrame(NSView::alloc(mtm), frame);
        let title = NSString::from_str("Speed Test");
        let button = unsafe {
            NSButton::buttonWithTitle_target_action(&title, Some(target), Some(sel!(runSpeedTest:)), mtm)
        };
        let mut button_width = 104.0;
        if let Some(icon) = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str("speedometer"), Some(&title)) {
            button.setImage(Some(&icon));
            button.setImagePosition(NSCellImagePosition::ImageOnly);
            button.setBordered(false);
            button.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
            button_width = 28.0;
        }
        button.setAccessibilityLabel(Some(&title));
        button.setToolTip(Some(&NSString::from_str("Speed Test: Measure download and upload using Apple’s servers. This test uses internet data.")));
        button.setFrame(rect(0.0, 4.0, button_width, 24.0));
        view.addSubview(&button);
        let label = |y| {
            let label = NSTextField::labelWithString(&NSString::from_str(""), mtm);
            label.setFont(Some(&font(11.0, W::Regular)));
            label.setTextColor(Some(&NSColor::secondaryLabelColor()));
            label.setFrame(rect(button_width + 4.0, y, frame.size.width - button_width - 4.0, 15.0));
            label.setHidden(true);
            view.addSubview(&label);
            label
        };
        let status = label(9.0);
        let upload = label(1.0);
        Rc::new(Self { view, button, status, upload, run: RefCell::new(None) })
    }

    pub fn view(&self) -> &NSView {
        &self.view
    }

    fn display(&self, status: &str, upload: Option<&str>) {
        let mut origin = self.status.frame().origin;
        origin.y = if upload.is_some() { 16.0 } else { 9.0 };
        self.status.setFrameOrigin(origin);
        self.status.setStringValue(&NSString::from_str(status));
        self.status.setHidden(false);
        self.upload.setStringValue(&NSString::from_str(upload.unwrap_or_default()));
        self.upload.setHidden(upload.is_none());
    }

    pub fn start(self: &Rc<Self>) {
        if self.run.borrow().is_some() {
            return;
        }
        let Ok(run) = Run::start() else {
            self.display("Couldn’t start speed test", None);
            return;
        };
        *self.run.borrow_mut() = Some(run);
        self.button.setEnabled(false);
        self.display("Testing…", None);

        let test = Rc::downgrade(self);
        let poll = RcBlock::new(move |timer: NonNull<NSTimer>| {
            if test.upgrade().is_none_or(|test| test.poll()) {
                unsafe { timer.as_ref() }.invalidate();
            }
        });
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.2, true, &poll) };
    }

    fn poll(&self) -> bool {
        let mut active = self.run.borrow_mut();
        let Some(run) = active.as_mut() else { return true };
        match run.poll() {
            Ok(None) => return false,
            Ok(Some(speeds)) => self.display(
                &format!("Download {:.1} Mbps", speeds.download),
                Some(&format!("Upload {:.1} Mbps", speeds.upload)),
            ),
            Err(error) => self.display(error, None),
        }
        *active = None;
        self.button.setEnabled(true);
        true
    }

    pub fn stop(&self) {
        self.run.borrow_mut().take();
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
}
